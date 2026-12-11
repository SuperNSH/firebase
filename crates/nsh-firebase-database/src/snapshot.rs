use serde_json::Value as Json;

use crate::database::DatabaseReference;
use crate::node::{Node, parse_path};
use crate::query::QueryParams;

#[derive(Clone)]
pub struct DataSnapshot {
    reference: DatabaseReference,
    node: Node,
    query: QueryParams,
}

impl DataSnapshot {
    pub(crate) fn new(reference: DatabaseReference, node: Node, query: QueryParams) -> Self {
        Self {
            reference,
            node,
            query,
        }
    }

    pub fn r#ref(&self) -> &DatabaseReference {
        &self.reference
    }

    pub fn key(&self) -> Option<String> {
        self.reference.key()
    }

    pub fn priority(&self) -> &Json {
        self.node.priority()
    }

    pub fn size(&self) -> usize {
        self.node.children().len()
    }

    pub fn children(&self) -> Vec<DataSnapshot> {
        self.query
            .sorted(&self.node)
            .into_iter()
            .map(|(key, node)| Self::new(self.reference.child(&key), node, QueryParams::default()))
            .collect()
    }

    pub fn exists(&self) -> bool {
        !self.node.is_empty()
    }

    pub fn val(&self) -> Json {
        self.node.to_json(false)
    }

    pub fn export_val(&self) -> Json {
        self.node.to_json(true)
    }

    pub fn child(&self, path: &str) -> DataSnapshot {
        Self::new(
            self.reference.child(path),
            self.node.at(&parse_path(path)),
            QueryParams::default(),
        )
    }

    pub fn has_child(&self, path: &str) -> bool {
        !self.node.at(&parse_path(path)).is_empty()
    }

    pub fn has_children(&self) -> bool {
        self.size() > 0
    }

    pub fn for_each(&self, action: impl FnMut(&DataSnapshot) -> bool) -> bool {
        self.children().iter().any(action)
    }
}

impl std::fmt::Debug for DataSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DataSnapshot")
            .field("path", &self.reference.path())
            .field("children", &self.size())
            .finish_non_exhaustive()
    }
}
