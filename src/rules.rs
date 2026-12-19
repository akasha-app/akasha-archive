use crate::error::{ArchiveError, Result};
use crate::index::Doc;
use crate::store::{FacetRow, Mark};
use crate::text::{self, normalize};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rules {
    #[serde(default)]
    tags: Vec<Rule>,
    #[serde(default)]
    topics: Vec<Rule>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    #[serde(alias = "tag", alias = "topic")]
    value: String,
    title_contains: Option<String>,
    text_contains: Option<String>,
}

impl Rule {
    fn matches(&self, title: &str, body: &str) -> bool {
        let title_ok = self
            .title_contains
            .as_ref()
            .is_none_or(|needle| title.contains(&normalize(needle)));
        let text_ok = self
            .text_contains
            .as_ref()
            .is_none_or(|needle| body.contains(&normalize(needle)));
        (self.title_contains.is_some() || self.text_contains.is_some()) && title_ok && text_ok
    }
}

impl Rules {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("rules.json");
        match std::fs::read_to_string(&path) {
            Ok(content) => serde_json::from_str(&content)
                .map_err(|e| ArchiveError::Configuration(format!("rules.json: {e}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
}

pub(crate) struct Topic {
    pub name: String,
    pub aliases: Vec<String>,
}

pub(crate) struct Vocabulary {
    pub topics: Vec<Topic>,
    pub tags: Vec<String>,
}

impl Vocabulary {
    pub fn build(
        docs: &[Doc],
        stored_topics: Vec<String>,
        stored_tags: Vec<String>,
        aliases: Vec<(String, String)>,
    ) -> Self {
        let mut topics: Vec<Topic> = Vec::new();
        let mut add_topic = |name: &str, alias: Option<&str>| {
            let key = normalize(name);
            let index = match topics.iter().position(|t| normalize(&t.name) == key) {
                Some(i) => i,
                None => {
                    topics.push(Topic {
                        name: name.to_string(),
                        aliases: Vec::new(),
                    });
                    topics.len() - 1
                }
            };
            if let Some(alias) = alias {
                topics[index].aliases.push(alias.to_string());
            }
        };
        for name in stored_topics.iter().map(String::as_str).chain(
            docs.iter()
                .flat_map(|d| text::list_field(d.front.as_deref(), "topics"))
                .collect::<Vec<_>>()
                .iter()
                .map(String::as_str),
        ) {
            add_topic(name, None);
        }
        for (topic, alias) in &aliases {
            add_topic(topic, Some(alias));
        }
        topics.sort_by_key(|t| normalize(&t.name));
        let mut tags: Vec<String> = Vec::new();
        for tag in stored_tags.into_iter().chain(
            docs.iter()
                .flat_map(|d| text::list_field(d.front.as_deref(), "tags")),
        ) {
            if !tags.iter().any(|t| normalize(t) == normalize(&tag)) {
                tags.push(tag);
            }
        }
        tags.sort_by_key(|t| normalize(t));
        Self { topics, tags }
    }

    pub fn topic_of_alias(&self, value: &str) -> Option<&str> {
        let key = normalize(value);
        self.topics
            .iter()
            .find(|t| t.aliases.iter().any(|a| normalize(a) == key))
            .map(|t| t.name.as_str())
    }

    pub fn canonical_topic(&self, value: &str) -> String {
        let key = normalize(value);
        self.topics
            .iter()
            .find(|t| normalize(&t.name) == key || t.aliases.iter().any(|a| normalize(a) == key))
            .map(|t| t.name.clone())
            .unwrap_or_else(|| value.to_string())
    }
}

#[derive(Default)]
pub(crate) struct Single {
    pub value: Option<(String, &'static str)>,
}

pub(crate) struct Valued {
    pub value: String,
    pub sources: Vec<&'static str>,
}

#[derive(Default)]
pub(crate) struct Classification {
    pub date: Single,
    pub kind: Single,
    pub topics: Vec<Valued>,
    pub tags: Vec<Valued>,
}

fn add(list: &mut Vec<Valued>, value: &str, source: &'static str) {
    let key = normalize(value);
    match list.iter_mut().find(|v| normalize(&v.value) == key) {
        Some(found) => {
            if !found.sources.contains(&source) {
                found.sources.push(source);
            }
        }
        None => list.push(Valued {
            value: value.to_string(),
            sources: vec![source],
        }),
    }
}

impl Classification {
    pub fn compute(doc: &Doc, facets: &[FacetRow], vocabulary: &Vocabulary, rules: &Rules) -> Self {
        let mut c = Self::default();
        let front = doc.front.as_deref();
        let rejected = |facet: &str, value: &str| {
            facets.iter().any(|f| {
                f.mark == Mark::Rejected
                    && f.facet == facet
                    && normalize(&f.value) == normalize(value)
            })
        };
        let explicit = |facet: &str| {
            facets
                .iter()
                .rev()
                .find(|f| f.mark == Mark::Explicit && f.facet == facet)
                .map(|f| f.value.clone())
        };
        for (facet, slot) in [("date", &mut c.date), ("kind", &mut c.kind)] {
            slot.value = explicit(facet)
                .map(|v| (v, "explicit"))
                .or_else(|| text::field(front, facet).map(|v| (v, "writer")))
                .filter(|(v, source)| *source == "explicit" || !rejected(facet, v));
        }
        let title = normalize(&doc.title);
        let body = normalize(&doc.body);
        for (facet, list) in [("topics", &mut c.topics), ("tags", &mut c.tags)] {
            for f in facets
                .iter()
                .filter(|f| f.facet == facet && f.mark == Mark::Explicit)
            {
                add(list, &f.value, "explicit");
            }
            for value in text::list_field(front, facet) {
                add(list, &value, "writer");
            }
            for f in facets
                .iter()
                .filter(|f| f.facet == facet && f.mark == Mark::Caller)
            {
                add(list, &f.value, "caller");
            }
        }
        for topic in &vocabulary.topics {
            let named = std::iter::once(&topic.name)
                .chain(&topic.aliases)
                .map(|n| normalize(n))
                .any(|n| !n.trim().is_empty() && (body.contains(&n) || title.contains(&n)));
            if named {
                add(&mut c.topics, &topic.name, "rule");
            }
        }
        for rule in &rules.topics {
            if rule.matches(&title, &body) {
                add(&mut c.topics, &rule.value, "rule");
            }
        }
        for rule in &rules.tags {
            if rule.matches(&title, &body) {
                add(&mut c.tags, &rule.value, "rule");
            }
        }
        c.topics
            .retain(|v| v.sources.contains(&"explicit") || !rejected("topics", &v.value));
        c.tags
            .retain(|v| v.sources.contains(&"explicit") || !rejected("tags", &v.value));
        c
    }

    pub fn has(&self, facet: &str, value: &str, explicit_only: bool) -> bool {
        let key = normalize(value);
        let list = if facet == "topics" {
            &self.topics
        } else {
            &self.tags
        };
        list.iter().any(|v| {
            normalize(&v.value) == key && (!explicit_only || v.sources.contains(&"explicit"))
        })
    }

    pub fn single(&self, facet: &str, explicit_only: bool) -> Option<&str> {
        let slot = if facet == "date" {
            &self.date
        } else {
            &self.kind
        };
        slot.value
            .as_ref()
            .filter(|(_, source)| !explicit_only || *source == "explicit")
            .map(|(v, _)| v.as_str())
    }

    pub fn values(&self, facet: &str) -> Vec<String> {
        let list = if facet == "topics" {
            &self.topics
        } else {
            &self.tags
        };
        list.iter().map(|v| v.value.clone()).collect()
    }

    pub fn to_json(&self) -> Value {
        let single = |s: &Single| match &s.value {
            Some((value, source)) => json!({ "value": value, "source": source }),
            None => Value::Null,
        };
        let list = |l: &[Valued]| {
            l.iter()
                .map(|v| json!({ "value": v.value, "sources": v.sources }))
                .collect::<Vec<_>>()
        };
        json!({
            "date": single(&self.date),
            "kind": single(&self.kind),
            "topics": list(&self.topics),
            "tags": list(&self.tags),
        })
    }
}
