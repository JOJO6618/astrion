//! Window or redacted display WGC. A stream owns its device and frame pool until the parent closes stdin.
use super::{inventory::verify_window, unlocked, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    io::{self, Read, Write},
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    core::{factory, Interface, Result as WinResult},
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        Imaging::BitmapDecoder,
    },
    Media::Ocr::OcrEngine,
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::IDXGIDevice},
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
            RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
        },
        UI::WindowsAndMessaging::IsIconic,
    },
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
fn apartment() -> Result<Apartment> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| "winrt_unavailable")?;
    Ok(Apartment)
}
pub(super) fn supported() -> bool {
    let Ok(_apt) = apartment() else { return false };
    GraphicsCaptureSession::IsSupported().unwrap_or(false)
}
pub(super) fn handle(req: &Value, own: &HashSet<u32>) -> Result<Value> {
    let _apt = apartment()?;
    if req["op"] == "recognize" {
        let bytes = STANDARD
            .decode(req["png"].as_str().ok_or("missing_png")?)
            .map_err(|_| "invalid_png")?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.len() > 32 * 1024 * 1024 {
            return Err("invalid_png".into());
        }
        return recognize(&bytes).map_err(|_| "ocr_unavailable".into());
    }
    if req.get("screen").is_some() {
        let screen = super::desktop::Screen::new(req, own)?;
        return stream(
            HWND::default(),
            || Ok(()),
            Some(&screen),
            req["op"] == "capture",
        );
    }
    let (win, _proc) = verify_window(req, own)?;
    let validate = || -> Result<()> {
        if !unlocked() {
            return Err("session_locked".into());
        }
        verify_window(req, own)?;
        if unsafe { IsIconic(win).as_bool() } {
            return Err("window_minimized".into());
        }
        Ok(())
    };
    validate()?;
    stream(win, validate, None, false)
}
fn recognize(bytes: &[u8]) -> WinResult<Value> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.get()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
    if decoder.PixelWidth()?.max(decoder.PixelHeight()?) > OcrEngine::MaxImageDimension()? {
        return Err(windows::core::Error::from_win32());
    }
    let bitmap = decoder.GetSoftwareBitmapAsync()?.get()?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    let mut regions = Vec::new();
    for line in result.Lines()? {
        let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, 0f32, 0f32);
        for word in line.Words()? {
            let r = word.BoundingRect()?;
            left = left.min(r.X);
            top = top.min(r.Y);
            right = right.max(r.X + r.Width);
            bottom = bottom.max(r.Y + r.Height);
        }
        if right > left && bottom > top {
            regions.push(json!({"kind":"text","text":line.Text()?.to_string(),"bounds":{"x":left,"y":top,"width":right-left,"height":bottom-top}}));
        }
    }
    Ok(json!({"regions":regions}))
}
fn gpu<T>(r: WinResult<T>) -> Result<T> {
    r.map_err(|_| "capture_unavailable".into())
}
fn stream(
    win: HWND,
    validate: impl Fn() -> Result<()>,
    screen: Option<&super::desktop::Screen>,
    once: bool,
) -> Result<Value> {
    let interop = gpu(factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>())?;
    let item: GraphicsCaptureItem = match screen {
        Some(s) => gpu(unsafe { interop.CreateForMonitor(s.monitor) })?,
        None => gpu(unsafe { interop.CreateForWindow(win) })?,
    };
    let size = gpu(item.Size())?;
    if screen.is_some_and(|s| {
        size.Width != s.rect.right - s.rect.left || size.Height != s.rect.bottom - s.rect.top
    }) {
        return Err("display_changed".into());
    }
    if size.Width <= 0
        || size.Height <= 0
        || i64::from(size.Width) * i64::from(size.Height) > 16777216
    {
        return Err("invalid_capture_size".into());
    }
    let (mut dev, mut ctx) = (None, None);
    gpu(unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
    })?;
    let dev = dev.ok_or("capture_device")?;
    let ctx = ctx.ok_or("capture_device")?;
    let dxgi: IDXGIDevice = gpu(dev.cast())?;
    let runtime: IDirect3DDevice =
        gpu(gpu(unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) })?.cast())?;
    let pool = gpu(Direct3D11CaptureFramePool::CreateFreeThreaded(
        &runtime,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        2,
        size,
    ))?;
    let session = gpu(pool.CreateCaptureSession(&item))?;
    let (stop, closed) = mpsc::channel();
    if !once {
        std::thread::spawn(move || {
            let _ = io::stdin().read(&mut [0]);
            let _ = stop.send(());
        });
    }
    let result = (|| -> Result<Value> {
        let mut last_scene = screen.map(|s| s.scene()).transpose()?;
        let started = Instant::now();
        gpu(session.SetIsCursorCaptureEnabled(false))?;
        gpu(session.StartCapture())?;
        let mut staging = None;
        let mut previous = Vec::new();
        let mut last = Instant::now();
        let mut output = io::stdout().lock();
        loop {
            if once {
                if started.elapsed() > Duration::from_secs(5) {
                    return Err("capture_timeout".into());
                }
                std::thread::sleep(Duration::from_millis(4));
            } else if closed
                .recv_timeout(Duration::from_millis(if screen.is_some() {
                    25
                } else {
                    66
                }))
                .is_ok()
            {
                break;
            }
            let scene = screen.map(|s| s.scene()).transpose()?;
            if scene != last_scene {
                previous.clear();
                if !once {
                    writeln!(output, "{{\"clear\":true}}").map_err(|_| "stream_closed")?;
                }
                last_scene = scene;
                for _ in 0..2 {
                    let _ = pool.TryGetNextFrame();
                }
                continue;
            }
            validate()?;
            if !once && last.elapsed() >= Duration::from_secs(2) {
                writeln!(output, "{{}}").map_err(|_| "stream_closed")?;
                last = Instant::now();
            }
            let Ok(frame) = pool.TryGetNextFrame() else {
                continue;
            };
            let access: IDirect3DDxgiInterfaceAccess = gpu(gpu(frame.Surface())?.cast())?;
            let texture: ID3D11Texture2D = gpu(unsafe { access.GetInterface() })?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { texture.GetDesc(&mut desc) };
            let current = gpu(frame.ContentSize())?;
            if current != size
                || (desc.Width, desc.Height) != (size.Width as u32, size.Height as u32)
            {
                return Err("window_changed".into());
            }
            if staging.is_none() {
                desc.Usage = D3D11_USAGE_STAGING;
                desc.BindFlags = 0;
                desc.MiscFlags = 0;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                gpu(unsafe { dev.CreateTexture2D(&desc, None, Some(&mut staging)) })?;
            }
            let buffer = staging.as_ref().ok_or("capture_device")?;
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            let mut data = Vec::with_capacity((desc.Width * desc.Height * 4) as usize);
            unsafe {
                ctx.CopyResource(buffer, &texture);
                gpu(ctx.Map(buffer, 0, D3D11_MAP_READ, 0, Some(&mut mapped)))?;
                for y in 0..desc.Height as usize {
                    let row = (mapped.pData as *const u8).add(y * mapped.RowPitch as usize);
                    data.extend_from_slice(std::slice::from_raw_parts(
                        row,
                        desc.Width as usize * 4,
                    ));
                }
                ctx.Unmap(buffer, 0);
            }
            gpu(frame.Close())?;
            if let Some(s) = &scene {
                s.redact(&mut data, desc.Width as usize);
            }
            if data == previous {
                continue;
            }
            previous.clone_from(&data);
            for px in data.chunks_exact_mut(4) {
                px.swap(0, 2);
                px[3] = 255;
            }
            let mut png = Vec::new();
            {
                let mut enc = png::Encoder::new(&mut png, desc.Width, desc.Height);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.set_compression(png::Compression::Fast);
                enc.write_header()
                    .map_err(|_| "png_failed")?
                    .write_image_data(&data)
                    .map_err(|_| "png_failed")?;
            }
            validate()?;
            if scene != screen.map(|s| s.scene()).transpose()? {
                previous.clear();
                continue;
            }
            if once {
                return Ok(json!({"png":STANDARD.encode(png),"scene":scene.map(|s|s.summary())}));
            }
            writeln!(output, "{{\"frame\":\"{}\"}}", STANDARD.encode(png))
                .map_err(|_| "stream_closed")?;
            last = Instant::now();
        }
        Ok(Value::Null)
    })();
    let _ = session.Close();
    let _ = pool.Close();
    result
}
