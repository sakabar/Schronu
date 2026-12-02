use schronu_shared::task_name::is_http_task_link;
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

pub(super) fn is_obsidian_search_uri(uri: &str) -> bool {
    uri.starts_with("obsidian://search?vault=")
}

pub(super) fn saved_session_uri<'a>(
    uris: &'a BTreeMap<String, String>,
    id: &str,
) -> Option<&'a str> {
    let id = Uuid::parse_str(id).ok()?;
    let mut buffer = Uuid::encode_buffer();
    let key: &str = id.hyphenated().encode_lower(&mut buffer);
    uris.get(key).map(String::as_str)
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum LinkStatus {
    Checking(u64),
    Available(String),
    Missing,
    Failed(String),
}

#[derive(Default)]
enum LinkTarget {
    #[default]
    Web,
    Obsidian,
}

#[derive(Default)]
pub(super) struct SessionLinks {
    target: LinkTarget,
    statuses: HashMap<String, LinkStatus>,
    next_request_id: u64,
    was_active: bool,
}

impl SessionLinks {
    pub(super) fn obsidian() -> Self {
        Self {
            target: LinkTarget::Obsidian,
            ..Self::default()
        }
    }

    pub(super) fn error_messages(&self) -> HashMap<String, String> {
        self.statuses
            .iter()
            .filter_map(|(id, status)| match status {
                LinkStatus::Failed(message) => Some((id.clone(), message.clone())),
                _ => None,
            })
            .collect()
    }

    pub(super) fn reconcile(&mut self, active: bool, task_ids: &[String]) -> Vec<(String, u64)> {
        let visible: HashSet<&str> = task_ids.iter().map(String::as_str).collect();
        self.statuses
            .retain(|task_id, _| visible.contains(task_id.as_str()));
        let reentered = active && !self.was_active;
        self.was_active = active;
        if !active {
            return Vec::new();
        }

        let pending: Vec<_> = task_ids
            .iter()
            .filter(|task_id| reentered || !self.statuses.contains_key(task_id.as_str()))
            .cloned()
            .collect();
        pending
            .into_iter()
            .map(|task_id| {
                self.next_request_id += 1;
                let request_id = self.next_request_id;
                self.statuses
                    .insert(task_id.clone(), LinkStatus::Checking(request_id));
                (task_id, request_id)
            })
            .collect()
    }

    pub(super) fn apply_result(
        &mut self,
        task_id: &str,
        request_id: u64,
        result: Result<Option<String>, String>,
    ) {
        if !matches!(self.statuses.get(task_id), Some(LinkStatus::Checking(id)) if *id == request_id)
        {
            return;
        }
        let status = match result {
            Ok(Some(url))
                if match self.target {
                    LinkTarget::Web => is_http_task_link(&url),
                    LinkTarget::Obsidian => is_obsidian_search_uri(&url),
                } =>
            {
                LinkStatus::Available(url)
            }
            Ok(_) if matches!(self.target, LinkTarget::Obsidian) => {
                LinkStatus::Failed("Obsidianの検索先が不正です。".into())
            }
            Ok(Some(_)) | Ok(None) => LinkStatus::Missing,
            Err(message) => LinkStatus::Failed(message),
        };
        self.statuses.insert(task_id.to_owned(), status);
    }

    pub(super) fn url_for(&self, task_id: &str) -> Option<&str> {
        match self.statuses.get(task_id) {
            Some(LinkStatus::Available(url)) => Some(url.as_str()),
            _ => None,
        }
    }

    pub(super) fn linkable_task_ids(&self) -> HashSet<String> {
        self.statuses
            .iter()
            .filter(|(_, status)| matches!(status, LinkStatus::Available(_)))
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub(super) fn errors(&self) -> Vec<String> {
        self.statuses
            .values()
            .filter_map(|status| match status {
                LinkStatus::Failed(message) => Some(message.clone()),
                _ => None,
            })
            .collect()
    }
}

#[cfg(all(feature = "web", target_arch = "wasm32"))]
pub(super) fn open_session_link(url: &str) -> Result<(), &'static str> {
    use wasm_bindgen::JsValue;

    let browser = web_sys::window().ok_or("browserを利用できません。")?;
    let new_tab = browser
        .open_with_url_and_target(url, "_blank")
        .ok()
        .flatten()
        .ok_or("新しいタブを開けませんでした。ポップアップの設定を確認してください。")?;
    if !matches!(
        js_sys::Reflect::set(
            new_tab.as_ref(),
            &JsValue::from_str("opener"),
            &JsValue::NULL
        ),
        Ok(true)
    ) {
        let _ = new_tab.close();
        return Err("新しいタブを安全に開けませんでした。");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::SessionLinks;

    #[test]
    fn urlの有無と失敗で操作可否を切り替える() {
        let mut links = SessionLinks::default();
        let ids = ["direct", "inherited", "missing", "failed"].map(str::to_owned);
        let requests = links.reconcile(true, &ids);
        assert!(links.linkable_task_ids().is_empty());
        links.apply_result(
            "direct",
            requests[0].1,
            Ok(Some("https://example.com/direct".into())),
        );
        links.apply_result(
            "inherited",
            requests[1].1,
            Ok(Some("https://example.com/parent".into())),
        );
        links.apply_result("missing", requests[2].1, Ok(None));
        links.apply_result(
            "failed",
            requests[3].1,
            Err("リンクを取得できませんでした。".into()),
        );
        assert_eq!(
            links.linkable_task_ids(),
            ["direct".into(), "inherited".into()].into()
        );
        assert_eq!(links.url_for("direct"), Some("https://example.com/direct"));
        assert_eq!(
            links.url_for("inherited"),
            Some("https://example.com/parent")
        );
        assert_eq!(links.url_for("missing"), None);
        assert_eq!(links.url_for("failed"), None);
        assert_eq!(links.errors(), ["リンクを取得できませんでした。"]);
        assert!(links.reconcile(true, &ids).is_empty());
        links.reconcile(false, &ids);
        assert_eq!(links.reconcile(true, &ids).len(), ids.len());
        assert!(links.linkable_task_ids().is_empty());
    }

    #[test]
    fn 削除後の遅延応答を無視し再追加時に再確認する() {
        let mut links = SessionLinks::default();
        let first = links.reconcile(true, &["task".into()])[0].1;
        links.reconcile(true, &[]);
        let second = links.reconcile(true, &["task".into()])[0].1;
        links.apply_result("task", first, Ok(Some("https://example.com/old".into())));
        assert!(links.linkable_task_ids().is_empty());
        links.apply_result("task", second, Ok(Some("https://example.com/new".into())));
        assert!(links.linkable_task_ids().contains("task"));
    }

    #[test]
    fn urlが未確認または存在しなければ開く先を返さない() {
        let mut links = SessionLinks::default();
        let request_id = links.reconcile(true, &["task".into()])[0].1;
        assert_eq!(links.url_for("task"), None);
        links.apply_result("task", request_id, Ok(Some("https://example.com".into())));
        assert_eq!(links.url_for("task"), Some("https://example.com"));
        links.reconcile(true, &[]);
        assert_eq!(links.url_for("task"), None);
    }
}
