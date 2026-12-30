use std::ptr::{null, null_mut};
use windows_sys::Win32::NetworkManagement::WiFi::*;

pub fn status() -> String {
    // Enumerate connected adapters only. Windows can deny access to SSID details.
    unsafe {
        let mut handle = null_mut();
        let mut list = null_mut();
        if WlanOpenHandle(2, null(), &mut 0, &mut handle) != 0 {
            return "Wi-Fi недоступен".into();
        }
        let mut label = "Wi-Fi недоступен".to_owned();
        if WlanEnumInterfaces(handle, null(), &mut list) == 0 {
            label = "Wi-Fi не подключён".into();
            let adapters = std::slice::from_raw_parts(
                (*list).InterfaceInfo.as_ptr(),
                (*list).dwNumberOfItems as usize,
            );
            for item in adapters {
                if item.isState != wlan_interface_state_connected {
                    continue;
                }
                label = "Wi-Fi подключён".into();
                let mut data = null_mut();
                let mut size = 0;
                if WlanQueryInterface(
                    handle,
                    &item.InterfaceGuid,
                    wlan_intf_opcode_current_connection,
                    null(),
                    &mut size,
                    &mut data,
                    null_mut(),
                ) == 0
                {
                    if size as usize >= size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
                        let info =
                            (*data.cast::<WLAN_CONNECTION_ATTRIBUTES>()).wlanAssociationAttributes;
                        let ssid = info.dot11Ssid;
                        let name = String::from_utf8_lossy(
                            &ssid.ucSSID[..(ssid.uSSIDLength as usize).min(32)],
                        );
                        label = format!(
                            "{} · {}%",
                            if name.is_empty() { "Wi-Fi" } else { &name },
                            info.wlanSignalQuality
                        );
                    }
                    WlanFreeMemory(data);
                }
                break;
            }
            WlanFreeMemory(list.cast());
        }
        WlanCloseHandle(handle, null());
        label
    }
}
