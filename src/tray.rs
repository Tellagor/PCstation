use tao::event_loop::EventLoopProxy;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};

use crate::{Action, Result};

pub fn create(proxy: EventLoopProxy<Action>) -> Result<TrayIcon> {
    let menu = Menu::new();
    let open = MenuItem::new("Открыть PCstation", true, None);
    let exit = MenuItem::new("Выйти из PCstation", true, None);
    menu.append_items(&[&open, &exit])?;
    let tray = TrayIconBuilder::new()
        .with_tooltip("PCstation")
        .with_icon(icon()?)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?;

    let (open, exit) = (open.id().clone(), exit.id().clone());
    let menu_proxy = proxy.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == open {
            let _ = menu_proxy.send_event(Action::ShowCenter);
        }
        if event.id == exit {
            let _ = menu_proxy.send_event(Action::Quit);
        }
    }));
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            let _ = proxy.send_event(Action::ShowCenter);
        }
    }));
    Ok(tray)
}

fn icon() -> Result<Icon> {
    let mut pixels = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            let screen = (3..29).contains(&x)
                && (5..23).contains(&y)
                && (!(6..26).contains(&x) || !(8..20).contains(&y));
            let stand = ((14..18).contains(&x) && (23..27).contains(&y))
                || ((9..23).contains(&x) && (27..30).contains(&y));
            pixels.extend_from_slice(if screen || stand {
                &[199, 236, 129, 255]
            } else {
                &[0, 0, 0, 0]
            });
        }
    }
    Ok(Icon::from_rgba(pixels, 32, 32)?)
}
