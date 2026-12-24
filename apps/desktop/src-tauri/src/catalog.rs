use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogModel {
    pub id: String,
    pub name: String,
    pub vision: bool,
    pub reasoning: bool,
    pub context: u64,
    pub efforts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogProvider {
    pub id: String,
    pub name: String,
    pub api_type: String,
    pub base_url: String,
    pub models: Vec<CatalogModel>,
}

#[derive(Deserialize)]
struct CatalogFile {
    providers: Vec<CatalogProvider>,
}

static CATALOG: OnceLock<Vec<CatalogProvider>> = OnceLock::new();

pub fn providers() -> &'static [CatalogProvider] {
    CATALOG.get_or_init(|| {
        serde_json::from_str::<CatalogFile>(include_str!("../resources/model_catalog.json"))
            .expect("invalid model catalog")
            .providers
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_populated() {
        let providers = providers();
        assert!(providers.len() > 100);
        for provider in providers {
            assert!(!provider.base_url.is_empty(), "{}", provider.id);
            assert!(matches!(
                provider.api_type.as_str(),
                "chat_completions" | "responses" | "anthropic_messages"
            ));
            assert!(!provider.models.is_empty(), "{}", provider.id);
        }
    }
}
