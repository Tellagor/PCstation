use crate::{Result, TOOLBAR_HEIGHT, Tv};
use serde_json::json;
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use windows::core::{HSTRING, w};
use wry::WebViewExtWindows;

// Forward a deliberate track selection from the controller to its own WebView.
pub(crate) fn music_gesture(view: &wry::WebView, expression: &str) -> Result {
    let params = json!({"expression": expression, "userGesture":true, "returnByValue":true});
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        view.webview().CallDevToolsProtocolMethod(
            w!("Runtime.evaluate"),
            &HSTRING::from(params.to_string()),
            &handler,
        )?;
    }
    Ok(())
}

pub(crate) fn play_selected(view: &wry::WebView, id: &str) -> Result {
    music_gesture(
        view,
        &format!(
            r#"(() => {{
        if (location.origin !== 'https://music.youtube.com' || new URL(location.href).searchParams.get('v') !== {}) return;
        const media = document.querySelector('ytmusic-player video, video.html5-main-video');
        if (media?.paused && !media.ended) void media.play().catch(() => {{}});
    }})()"#,
            json!(id)
        ),
    )
}

impl Tv {
    pub fn pointer(&mut self, [dx, dy, sx, sy]: [i32; 4], click: bool) -> Result {
        let size = self
            .window
            .inner_size()
            .to_logical::<i32>(self.window.scale_factor());
        let (width, height) = if self.active_tab == crate::MUSIC_TAB {
            (
                (size.width as f64 * crate::MUSIC_WIDTH).round() as i32,
                size.height,
            )
        } else {
            (size.width, size.height - TOOLBAR_HEIGHT as i32)
        };
        let (x, y) = self.cursor.get_or_insert((width / 2, height / 2));
        *x = (*x + dx).clamp(0, (width - 1).max(0));
        *y = (*y + dy).clamp(0, (height - 1).max(0));
        let (x, y) = (*x, *y);
        if let Some(view) = self.active_browser() {
            dispatch(view, x, y, dx != 0 || dy != 0, sx, sy, click)?;
        }
        Ok(())
    }
}
fn dispatch(
    view: &wry::WebView,
    x: i32,
    y: i32,
    moved: bool,
    sx: i32,
    sy: i32,
    click: bool,
) -> Result {
    let send = |params: serde_json::Value| -> Result {
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        unsafe {
            view.webview().CallDevToolsProtocolMethod(
                w!("Input.dispatchMouseEvent"),
                &HSTRING::from(params.to_string()),
                &handler,
            )?
        };
        Ok(())
    };
    if click {
        view.focus()?;
        for kind in ["mousePressed", "mouseReleased"] {
            send(
                json!({"type":kind,"x":x,"y":y,"button":"left","clickCount":1,"buttons":if kind=="mousePressed"{1}else{0}}),
            )?;
        }
    } else {
        if moved {
            send(json!({"type":"mouseMoved","x":x,"y":y}))?;
        }
        if sx != 0 || sy != 0 {
            send(json!({"type":"mouseWheel","x":x,"y":y,"deltaX":sx,"deltaY":sy}))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::RefCell,
        rc::Rc,
        time::{Duration, Instant},
    };
    use tao::{
        event_loop::EventLoopBuilder, platform::windows::EventLoopBuilderExtWindows,
        window::WindowBuilder,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    use wry::{WebViewBuilder, WebViewBuilderExtWindows};
    #[test]
    #[ignore = "requires WebView2 in an interactive Windows session"]
    fn chromium_click_and_scroll() {
        let events = EventLoopBuilder::<()>::with_user_event()
            .with_any_thread(true)
            .build();
        let window = WindowBuilder::new()
            .with_visible(false)
            .build(&events)
            .unwrap();
        let messages = Rc::new(RefCell::new(Vec::new()));
        let received = messages.clone();
        let view=WebViewBuilder::new()
            .with_https_scheme(true)
            .with_custom_protocol("testview".into(),|_,_|wry::http::Response::builder().header("Content-Type","text/html").body(std::borrow::Cow::Owned(br#"<!doctype html><body style="height:5000px"><input style="width:220px;height:80px"><script>onload=()=>ipc.postMessage('ready');onmousemove=e=>ipc.postMessage(e.target.tagName);onclick=e=>ipc.postMessage('click-'+e.target.tagName);onscroll=()=>ipc.postMessage('scroll');</script>"#.to_vec())).unwrap())
            .with_ipc_handler(move|req|{if crate::http_url(&req.uri().to_string()){received.borrow_mut().push(req.into_body());}})
            .with_initialization_script(include_str!("../frontend/dist/pointer.js"))
            .with_url("testview://local/test")
            .build(&window).unwrap();
        let wait = |what: &str| {
            let end = Instant::now() + Duration::from_secs(5);
            while Instant::now() < end {
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                if messages.borrow().iter().any(|m| m == what) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            panic!("missing {what}, received {:?}", messages.borrow());
        };
        wait("ready");
        dispatch(&view, 40, 40, true, 0, 0, false).unwrap();
        wait("INPUT");
        dispatch(&view, 40, 40, false, 0, 0, true).unwrap();
        wait("edit");
        dispatch(&view, 50, 180, false, 0, 180, false).unwrap();
        wait("scroll");
    }
}
