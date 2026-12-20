// A bounded WGC measurement on one synthetic window. No image output.
use std::time::{Duration, Instant};
use windows::core::{factory, Interface, Result};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem};
use windows::Graphics::DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

fn run() -> Result<()> {
    let start=Instant::now();
    let mut args=std::env::args().skip(1);
    let hwnd=HWND(args.next().unwrap().parse::<isize>().unwrap() as _);
    let pid=args.next().unwrap().parse::<u32>().unwrap();
    let valid=|| {
        let mut owner=0;
        unsafe { GetWindowThreadProcessId(hwnd,Some(&mut owner)) };
        assert!(owner!=0 && owner==pid);
    };
    valid();
    let interop: IGraphicsCaptureItemInterop=factory::<GraphicsCaptureItem,IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem=unsafe { interop.CreateForWindow(hwnd)? };
    let (mut dev,mut ctx)=(None,None);
    unsafe { D3D11CreateDevice(None,D3D_DRIVER_TYPE_HARDWARE,HMODULE::default(),D3D11_CREATE_DEVICE_BGRA_SUPPORT,None,D3D11_SDK_VERSION,Some(&mut dev),None,Some(&mut ctx))? };
    let dev=dev.unwrap();
    let ctx=ctx.unwrap();
    let dxgi: IDXGIDevice=dev.cast()?;
    let runtime: IDirect3DDevice=unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
    let size=item.Size()?;
    let pool=Direct3D11CaptureFramePool::CreateFreeThreaded(&runtime,DirectXPixelFormat::B8G8R8A8UIntNormalized,2,size)?;
    let session=pool.CreateCaptureSession(&item)?;
    session.SetIsCursorCaptureEnabled(false)?;
    session.StartCapture()?;
    let mut first=None;
    let mut staging=None;
    let mut previous=Vec::new();
    let (mut changes,mut frames,mut bytes)=(0,0,0);
    while start.elapsed().as_secs()<5 {
        if first.is_some_and(|t:Instant|t.elapsed().as_millis()>=2000) { break; }
        let Ok(frame)=pool.TryGetNextFrame() else { std::thread::sleep(Duration::from_millis(2));continue; };
        valid();
        first.get_or_insert_with(Instant::now);
        let access: IDirect3DDxgiInterfaceAccess=frame.Surface()?.cast()?;
        let texture: ID3D11Texture2D=unsafe {access.GetInterface()?};
        let mut desc=D3D11_TEXTURE2D_DESC::default();
        unsafe {texture.GetDesc(&mut desc)};
        assert_eq!((desc.Width,desc.Height),(size.Width as u32,size.Height as u32));
        if staging.is_none() {
            desc.Usage=D3D11_USAGE_STAGING;
            desc.BindFlags=0;
            desc.MiscFlags=0;
            desc.CPUAccessFlags=D3D11_CPU_ACCESS_READ.0 as u32;
            unsafe {dev.CreateTexture2D(&desc,None,Some(&mut staging))?};
        }
        let buffer=staging.as_ref().unwrap();
        let mut mapped=D3D11_MAPPED_SUBRESOURCE::default();
        let mut data=Vec::with_capacity((desc.Width*desc.Height*4) as usize);
        unsafe {
            ctx.CopyResource(buffer,&texture);
            ctx.Map(buffer,0,D3D11_MAP_READ,0,Some(&mut mapped))?;
            for y in 0..desc.Height as usize {
                let row=(mapped.pData as *const u8).add(y*mapped.RowPitch as usize);
                data.extend_from_slice(std::slice::from_raw_parts(row,desc.Width as usize*4));
            }
            ctx.Unmap(buffer,0);
        }
        frame.Close()?;
        for px in data.chunks_exact_mut(4) { px.swap(0,2); px[3]=255; }
        if previous!=data { changes+=1; }
        let mut png=Vec::new();
        {
            let mut enc=png::Encoder::new(&mut png,desc.Width,desc.Height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&data).unwrap();
        }
        bytes+=png.len();
        previous=data;
        frames+=1;
    }
    let first=first.expect("no frame");
    println!("{{\"width\":{},\"height\":{},\"first_ms\":{},\"duration_ms\":{},\"frames\":{},\"changed_including_first\":{},\"png_bytes\":{}}}",size.Width,size.Height,first.duration_since(start).as_millis(),first.elapsed().as_millis(),frames,changes,bytes);
    session.Close()?;
    pool.Close()?;
    Ok(())
}
fn main() -> Result<()> {
    unsafe {RoInitialize(RO_INIT_MULTITHREADED)?};
    let result=run();
    unsafe {RoUninitialize()};
    result
}
