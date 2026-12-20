//! Window-scoped selection, without keyboard shortcuts or clipboard use.
use super::impl_::ToolState;
use crate::win32::{
    combo::{class_name, send},
    edit::edit_for_window,
};
use anyhow::{ensure, Context, Result};
use async_trait::async_trait;
use cua_driver_core::{
    protocol::ToolResult,
    tool::{Tool, ToolDef},
};
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};
use windows::{
    core::Interface,
    Win32::{
        Foundation::HWND,
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        },
        UI::{
            Accessibility::*,
            WindowsAndMessaging::{
                GetAncestor, GetWindowLongW, GetWindowThreadProcessId, GA_ROOT, GWL_STYLE,
                WM_GETTEXT, WM_GETTEXTLENGTH,
            },
        },
    },
};

pub(super) struct SelectTextTool {
    pub state: Arc<ToolState>,
}
const LIMIT: i32 = 1_048_576;
const EM_SETSEL: u32 = 0x00b1;
const EM_GETSEL: u32 = 0x00b0;

#[async_trait]
impl Tool for SelectTextTool {
    fn def(&self) -> &ToolDef {
        static DEF: OnceLock<ToolDef> = OnceLock::new();
        DEF.get_or_init(|| ToolDef {
            name: "select_text".into(), description: "Select a literal occurrence, a UTF-16 range or all text in an admitted edit or document. Verify both endpoints.".into(),
            input_schema: json!({"type":"object","required":["pid","window_id","astrion_guard"],"properties":{
                "session":cua_driver_core::tool_schema::session_schema(),"pid":{"type":"integer"},"window_id":{"type":"integer"},
                "element_token":cua_driver_core::tool_schema::element_token_schema(),
                "text":{"type":"string"},"occurrence":{"type":"integer"},"location":{"type":"integer"},"length":{"type":"integer"},
                "all":{"type":"boolean"},"delivery_mode":{"type":"string"},"astrion_guard":{"type":"object","additionalProperties":true}
            },"additionalProperties":false}),
            read_only:false, destructive:false, idempotent:true, open_world:true,
        })
    }
    async fn invoke(&self, args: Value) -> ToolResult {
        let (Some(pid), Some(hwnd)) = (
            args["pid"].as_u64().and_then(|n| u32::try_from(n).ok()),
            args["window_id"].as_u64(),
        ) else {
            return ToolResult::error("window_changed");
        };
        let admitted = if args.get("element_token").is_some() {
            let resolved = match self.state.snapshots.resolve(pid as i32, &args) {
                Ok(r) => r,
                Err(e) => return e,
            };
            let (_, bound, element) = resolved.into_parts(None);
            if bound != Some(hwnd)
                || !element
                    .as_ref()
                    .is_some_and(|e| e.is_uia() && e.as_ptr() != 0)
            {
                return ToolResult::error("stale_element");
            }
            element
        } else {
            None
        };
        let result = tokio::task::spawn_blocking(move || -> Result<_> {
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            }
            let _apt = Apartment;
            let uia: IUIAutomation =
                unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? };
            let root = HWND(hwnd as *mut _);
            let g = &args["astrion_guard"];
            let element = if let Some(ref e) = admitted {
                let raw = std::mem::ManuallyDrop::new(unsafe {
                    IUIAutomationElement::from_raw(e.as_ptr() as *mut _)
                });
                IUIAutomationElement::clone(&raw)
            } else {
                unsafe { uia.GetFocusedElement() }.context("ambiguous_text_field")?
            };
            let handle = unsafe { element.CurrentNativeWindowHandle() }?;
            let validate = || -> Result<()> {
                crate::windows_guard::verify_selection(g, root)?;
                unsafe {
                    ensure!(
                        element.CurrentNativeWindowHandle()? == handle,
                        "window_changed"
                    );
                    if !handle.is_invalid() {
                        let mut owner = 0;
                        GetWindowThreadProcessId(handle, Some(&mut owner));
                        ensure!(
                            owner == pid && GetAncestor(handle, GA_ROOT) == root,
                            "window_changed"
                        );
                    }
                    ensure!(element.CurrentProcessId()? == pid as i32, "window_changed");
                    ensure!(
                        element.CurrentIsEnabled()?.as_bool()
                            && !element.CurrentIsPassword()?.as_bool(),
                        "protected_text_field"
                    );
                    let role = element.CurrentControlType()?;
                    ensure!(
                        role == UIA_EditControlTypeId || role == UIA_DocumentControlTypeId,
                        "unsupported_text_field"
                    );
                    let native = if let Some(ref e) = admitted {
                        HWND(e.nearest_native_window_handle().context("window_changed")? as *mut _)
                    } else {
                        ensure!(
                            element.CurrentHasKeyboardFocus()?.as_bool(),
                            "ambiguous_text_field"
                        );
                        let walker = uia.RawViewWalker()?;
                        let mut current = element.clone();
                        for _ in 0..64 {
                            if !current.CurrentNativeWindowHandle()?.is_invalid() {
                                break;
                            }
                            current = walker.GetParentElement(&current)?;
                        }
                        current.CurrentNativeWindowHandle()?
                    };
                    ensure!(
                        !native.is_invalid() && GetAncestor(native, GA_ROOT) == root,
                        "window_changed"
                    );
                }
                Ok(())
            };
            validate()?;
            let _no_activate = (args["delivery_mode"] != "foreground")
                .then(|| crate::input::NoActivateGuard::arm(root));
            let raw = handle.0 as isize;
            let range = if let Some(kind) = native_edit(raw)? {
                select_edit(raw, kind, &args, &validate)?
            } else {
                select_uia(&element, &args, &validate)?
            };
            validate().context("selection_unverified")?;
            Ok(range)
        })
        .await;
        match result {
            Ok(Ok((start, end))) => ToolResult::text("Selected text range")
                .with_structured(json!({"verified":true,"location":start,"length":end-start})),
            Ok(Err(e)) => {
                let error = e.to_string();
                let code = match error.as_str() {
                    "invalid_text_range"
                    | "text_not_found"
                    | "ambiguous_text_field"
                    | "protected_text_field"
                    | "unsupported_text_field"
                    | "text_too_large"
                    | "selection_unverified"
                    | "window_changed"
                    | "user_in_control"
                    | "text_changed" => error.as_str(),
                    _ => "selection_unverified",
                };
                ToolResult::error(code).with_structured(json!({"code":code,"effect":if code=="selection_unverified" {"unverifiable"} else {"refused"}}))
            }
            Err(_) => ToolResult::error("selection_unverified"),
        }
    }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn requested(value: &str, a: &Value) -> Result<(usize, usize)> {
    let units: Vec<_> = value.encode_utf16().collect();
    ensure!(units.len() <= LIMIT as usize, "text_too_large");
    if a["all"] == true {
        return Ok((0, units.len()));
    }
    if let Some(text) = a["text"].as_str() {
        let n = a["occurrence"].as_u64().unwrap_or(1);
        ensure!(
            !text.is_empty() && (1..=10000).contains(&n),
            "invalid_text_range"
        );
        let (offset, _) = value
            .match_indices(text)
            .nth(n as usize - 1)
            .context("text_not_found")?;
        let start = value[..offset].encode_utf16().count();
        return Ok((start, start + text.encode_utf16().count()));
    }
    let start = a["location"].as_u64().context("invalid_text_range")? as usize;
    let end = start
        .checked_add(a["length"].as_u64().context("invalid_text_range")? as usize)
        .context("invalid_text_range")?;
    ensure!(
        end <= units.len()
            && [start, end]
                .iter()
                .all(|&i| i == units.len() || !(0xdc00..=0xdfff).contains(&units[i])),
        "invalid_text_range"
    );
    Ok((start, end))
}

#[derive(Clone, Copy, PartialEq)]
enum NativeEdit {
    Plain,
    Rich,
}

fn native_edit(hwnd: isize) -> Result<Option<NativeEdit>> {
    if hwnd == 0 {
        return Ok(None);
    }
    let class = class_name(hwnd).to_ascii_lowercase();
    let control = if class.starts_with("windowsforms") {
        class.split('.').nth(1).unwrap_or("")
    } else {
        &class
    };
    let rich = matches!(control, "richedit20w" | "richedit50w");
    if !rich && !crate::win32::edit::is_edit_class(&class) {
        return Ok(None);
    }
    const ES_PASSWORD: i32 = 0x0020;
    let style = unsafe { GetWindowLongW(HWND(hwnd as *mut _), GWL_STYLE) };
    ensure!(style & ES_PASSWORD == 0, "protected_text_field");
    if rich {
        Ok(Some(NativeEdit::Rich))
    } else {
        edit_for_window(hwnd).context("unsupported_text_field")?;
        Ok(Some(NativeEdit::Plain))
    }
}

fn select_edit(
    hwnd: isize,
    kind: NativeEdit,
    a: &Value,
    validate: &impl Fn() -> Result<()>,
) -> Result<(usize, usize)> {
    let read = || -> Result<String> {
        let n = send(hwnd, WM_GETTEXTLENGTH, 0, 0).context("unsupported_text_field")?;
        ensure!((0..=LIMIT as isize).contains(&n), "text_too_large");
        let mut data = vec![0u16; n as usize + 1];
        let copied = send(hwnd, WM_GETTEXT, data.len(), data.as_mut_ptr() as isize)
            .context("unsupported_text_field")?;
        ensure!(n == copied, "text_changed");
        Ok(String::from_utf16(&data[..n as usize])?)
    };
    let text = read()?;
    // RichEdit 2+ counts paragraph marks as one unit. WM_GETTEXT expands them to CRLF.
    let (start, end) = if kind == NativeEdit::Rich {
        requested(&text.replace("\r\n", "\n"), a)?
    } else {
        requested(&text, a)?
    };
    ensure!(
        native_edit(hwnd)? == Some(kind) && read()? == text,
        "text_changed"
    );
    validate()?;
    send(hwnd, EM_SETSEL, start, end as isize).context("selection_unverified")?;
    let (mut left, mut right) = (0u32, 0u32);
    send(
        hwnd,
        EM_GETSEL,
        (&mut left as *mut u32) as usize,
        (&mut right as *mut u32) as isize,
    )
    .context("selection_unverified")?;
    ensure!(
        (left as usize, right as usize) == (start, end) && read().ok().as_ref() == Some(&text),
        "selection_unverified"
    );
    Ok((start, end))
}

// UIA's Character can span several UTF-16 units (emoji, CRLF, combining marks).
// Measure each candidate prefix. Refuse an endpoint inside a provider unit.
fn prefix(
    doc: &IUIAutomationTextRange,
    offset: usize,
    text: &str,
) -> Result<IUIAutomationTextRange> {
    unsafe {
        let mut low = 0;
        let mut high = offset;
        while low <= high {
            let guess = (low + high) / 2;
            let r = doc.Clone()?;
            r.MoveEndpointByRange(
                TextPatternRangeEndpoint_End,
                doc,
                TextPatternRangeEndpoint_Start,
            )?;
            if guess != 0 {
                r.MoveEndpointByUnit(
                    TextPatternRangeEndpoint_End,
                    TextUnit_Character,
                    guess as i32,
                )?;
            }
            let s = r.GetText(LIMIT + 1)?.to_string();
            let n = s.encode_utf16().count();
            ensure!(text.starts_with(&s), "text_changed");
            if n == offset {
                return Ok(r);
            }
            if n < offset {
                low = guess + 1;
            } else if guess > 0 {
                high = guess - 1;
            } else {
                break;
            }
        }
    }
    anyhow::bail!("invalid_text_range")
}
fn select_uia(
    e: &IUIAutomationElement,
    a: &Value,
    validate: &impl Fn() -> Result<()>,
) -> Result<(usize, usize)> {
    unsafe {
        let pattern: IUIAutomationTextPattern = e
            .GetCurrentPattern(UIA_TextPatternId)
            .and_then(|p| p.cast())
            .context("unsupported_text_field")?;
        ensure!(
            pattern.SupportedTextSelection()? != SupportedTextSelection_None,
            "unsupported_text_field"
        );
        let doc = pattern.DocumentRange()?;
        let text = doc.GetText(LIMIT + 1)?.to_string();
        let (start, end) = requested(&text, a)?;
        let range = doc.Clone()?;
        if start != 0 {
            range.MoveEndpointByRange(
                TextPatternRangeEndpoint_Start,
                &prefix(&doc, start, &text)?,
                TextPatternRangeEndpoint_End,
            )?;
        }
        if end != text.encode_utf16().count() {
            range.MoveEndpointByRange(
                TextPatternRangeEndpoint_End,
                &prefix(&doc, end, &text)?,
                TextPatternRangeEndpoint_End,
            )?;
        }
        ensure!(
            pattern.DocumentRange()?.GetText(LIMIT + 1)?.to_string() == text,
            "text_changed"
        );
        validate()?;
        range.Select().context("selection_unverified")?;
        let actual =
            super::type_text::read_text_selection_split(e).context("selection_unverified")?;
        ensure!(
            actual.0.encode_utf16().count() == start
                && actual.1.encode_utf16().count() == end - start
                && actual.0 + &actual.1 + &actual.2 == text,
            "selection_unverified"
        );
        Ok((start, end))
    }
}
