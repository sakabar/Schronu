use crate::client::state::ActiveTab;
use crate::client::time_model::format_hh_mm_ss;
use dioxus::prelude::*;

#[cfg(all(feature = "web", target_arch = "wasm32"))]
mod browser;
#[cfg(all(feature = "web", target_arch = "wasm32"))]
pub(super) use browser::{
    use_tab_shortcuts, BrowserApp, DisplayTimezone, DisplayTimezoneSettings, OfflineMenuAction,
};

pub fn app() -> Element {
    rsx! {
        document::Stylesheet { href: asset!("/assets/main.css") }
        super::task_id_copy::CopyTaskIdProvider {
            AppBody {}
        }
    }
}

#[component]
pub(super) fn InteractiveShell(blocked: bool, children: Element) -> Element {
    rsx! {
        main {
            id: "schronu-web-ready",
            class: "shell",
            inert: blocked.then_some("true"),
            aria_busy: blocked,
            {children}
        }
    }
}

#[component]
pub(super) fn RestoringShell() -> Element {
    rsx! {
        InteractiveShell { blocked: false,
            p { role: "status", "画面を復元しています…" }
        }
    }
}

#[component]
pub(super) fn SessionChrome(active_tab: ActiveTab, children: Element) -> Element {
    if active_tab == ActiveTab::Session {
        rsx! { {children} }
    } else {
        rsx! {}
    }
}

#[component]
fn AppBody() -> Element {
    #[cfg(all(feature = "web", target_arch = "wasm32"))]
    {
        return rsx! { super::offline_host::OfflineHost {} };
    }

    #[cfg(not(all(feature = "web", target_arch = "wasm32")))]
    rsx! { RestoringShell {} }
}

// All variants remain available for build-time configuration.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TimeDisplayMode {
    Sleep,
    Buffer,
    Hidden,
}

pub(super) const TIME_DISPLAY_MODE: TimeDisplayMode = TimeDisplayMode::Sleep;

#[component]
pub(super) fn BufferPanel(
    value: Option<i128>,
    #[props(default = TIME_DISPLAY_MODE)] mode: TimeDisplayMode,
    estimate_basis: Option<String>,
) -> Element {
    const BASE_SLEEP_MINUTES: i128 = 420;

    let display_name = match mode {
        TimeDisplayMode::Sleep => "睡眠時間",
        TimeDisplayMode::Buffer => "余裕時間",
        TimeDisplayMode::Hidden => return rsx! {},
    };
    let display_label = estimate_basis
        .filter(|_| mode == TimeDisplayMode::Buffer)
        .map(|basis| format!("{display_name} · {basis}"))
        .unwrap_or_else(|| display_name.to_owned());
    let Some(value) = value else {
        return rsx! {
            section { class: "buffer-panel", aria_label: display_name,
                span { class: "buffer-label", "{display_label}" }
                strong { "未取得" }
            }
        };
    };
    let class = if value < 0 {
        "buffer-value is-negative"
    } else {
        "buffer-value"
    };
    let label = match mode {
        TimeDisplayMode::Sleep => format_hh_mm_ss(value + BASE_SLEEP_MINUTES * 60),
        _ if value > 0 => format!("+{}", format_hh_mm_ss(value)),
        _ => format_hh_mm_ss(value),
    };
    let panel_label = match mode {
        TimeDisplayMode::Sleep if value < 0 => {
            let deficit = format_hh_mm_ss(value);
            format!(
                "睡眠時間 {label}、基準より{}不足",
                deficit.trim_start_matches('-')
            )
        }
        TimeDisplayMode::Sleep => display_name.to_owned(),
        _ => format!("{display_name} {label}"),
    };
    rsx! {
        section {
            id: "schronu-buffer-ready",
            class: "buffer-panel",
            aria_label: panel_label,
            span { class: "buffer-label", "{display_label}" }
            strong { class, "{label}" }
        }
    }
}

#[component]
pub(super) fn LoadingOverlay() -> Element {
    rsx! {
        div {
            class: "loading-overlay",
            role: "status",
            aria_live: "polite",
            aria_busy: "true",
            div { class: "loading-indicator",
                span { class: "loading-spinner", aria_hidden: "true" }
                span { "通信中…" }
            }
        }
    }
}

#[component]
pub(super) fn BackgroundRefreshStatus(
    has_cached_list: bool,
    failed: bool,
    #[props(default)] on_retry: EventHandler<()>,
) -> Element {
    let message = match (has_cached_list, failed) {
        (true, false) => "前回の表示です。最新状態を確認中…",
        (true, true) => "前回の表示です。最新状態を確認できませんでした。",
        (false, false) => "最新状態を確認中…",
        (false, true) => "最新状態を確認できませんでした。",
    };
    rsx! {
        section { class: "background-refresh-status", role: if failed { "alert" } else { "status" },
            span { "{message}" }
            if failed {
                button {
                    r#type: "button",
                    onclick: move |_| on_retry.call(()),
                    "再試行"
                }
            }
        }
    }
}

#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
const NAVIGATION_TABS: [(ActiveTab, &str); 4] = [
    (ActiveTab::Session, "セッション"),
    (ActiveTab::List, "一覧"),
    (ActiveTab::Load, "負荷"),
    (ActiveTab::Create, "作成"),
];

#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
pub(super) fn adjacent_tab(
    active_tab: ActiveTab,
    key: &str,
    create_disabled: bool,
) -> Option<ActiveTab> {
    let tabs = if create_disabled {
        &NAVIGATION_TABS[..3]
    } else {
        &NAVIGATION_TABS[..]
    };
    let offset = match key {
        "ArrowLeft" | "h" | "H" => tabs.len() - 1,
        "ArrowRight" | "l" | "L" => 1,
        _ => return None,
    };
    let current = tabs.iter().position(|&(tab, _)| tab == active_tab)?;
    Some(tabs[(current + offset) % tabs.len()].0)
}

#[cfg(test)]
#[test]
fn tab_navigation_shortcuts_wrap_in_display_order() {
    use ActiveTab::{Create, List, Load, Session};

    assert_eq!(adjacent_tab(Load, "ArrowRight", true), Some(Session));
    assert_eq!(adjacent_tab(Session, "h", true), Some(Load));
    for (current, left, right) in [
        (Session, Create, List),
        (List, Session, Load),
        (Load, List, Create),
        (Create, Load, Session),
    ] {
        for key in ["ArrowLeft", "h", "H"] {
            assert_eq!(
                adjacent_tab(current, key, false),
                Some(left),
                "{current:?} + {key}"
            );
        }
        for key in ["ArrowRight", "l", "L"] {
            assert_eq!(
                adjacent_tab(current, key, false),
                Some(right),
                "{current:?} + {key}"
            );
        }
        assert_eq!(adjacent_tab(current, "ArrowUp", false), None);
    }
}

#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
#[component]
pub(super) fn NavigationTabs(
    active_tab: ActiveTab,
    #[props(default)] create_disabled: bool,
    on_switch: EventHandler<ActiveTab>,
) -> Element {
    rsx! {
        nav { class: "tabs", aria_label: "表示切替",
            for (tab, label) in NAVIGATION_TABS {
                TabButton {
                    key: "{label}",
                    label,
                    selected: active_tab == tab,
                    disabled: create_disabled && tab == ActiveTab::Create,
                    onclick: move |_| on_switch.call(tab),
                }
            }
        }
    }
}

#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
#[component]
fn TabButton(
    #[props(default)] disabled: bool,
    label: &'static str,
    selected: bool,
    onclick: EventHandler<MouseEvent>,
) -> Element {
    let class = if selected {
        "tab-button is-selected"
    } else {
        "tab-button"
    };
    rsx! {
        button { class, r#type: "button", aria_pressed: selected, disabled, onclick, "{label}" }
    }
}
