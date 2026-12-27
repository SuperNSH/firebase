use nsh_firebase_core::FirebaseError;
use serde_json::{Value as JsonValue, json};

use crate::{
    aggregate::{AggregateField, AggregateQuery},
    codec::encode_argument,
    converter::WithConverter,
    engine::{LiveChange, Raised},
    expression::Expression,
    field_path::{FieldPath, IntoFieldPath},
    firestore::Firestore,
    matcher::{LiveTarget, split_server_path},
    pipeline::{Pipeline, PipelineSource, conditions, constant_of, exists},
    snapshot::{DocumentChangeType, DocumentSnapshot, QuerySnapshot},
    value::Value,
    wire::{Object, invalid_argument},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhereOp {
    Equal,
    LessThan,
    LessThanOrEqual,
    GreaterThan,
    GreaterThanOrEqual,
    NotEqual,
    ArrayContains,
    In,
    NotIn,
    ArrayContainsAny,
}

impl WhereOp {
    pub fn as_client(self) -> &'static str {
        match self {
            Self::Equal => "==",
            Self::LessThan => "<",
            Self::LessThanOrEqual => "<=",
            Self::GreaterThan => ">",
            Self::GreaterThanOrEqual => ">=",
            Self::NotEqual => "!=",
            Self::ArrayContains => "array-contains",
            Self::In => "in",
            Self::NotIn => "not-in",
            Self::ArrayContainsAny => "array-contains-any",
        }
    }

    fn from_wire(op: &str) -> Option<Self> {
        Some(match op {
            "EQUAL" => Self::Equal,
            "LESS_THAN" => Self::LessThan,
            "LESS_THAN_OR_EQUAL" => Self::LessThanOrEqual,
            "GREATER_THAN" => Self::GreaterThan,
            "GREATER_THAN_OR_EQUAL" => Self::GreaterThanOrEqual,
            "NOT_EQUAL" => Self::NotEqual,
            "ARRAY_CONTAINS" => Self::ArrayContains,
            "IN" => Self::In,
            "NOT_IN" => Self::NotIn,
            "ARRAY_CONTAINS_ANY" => Self::ArrayContainsAny,
            _ => return None,
        })
    }

    fn pipeline_function(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::LessThan => "less_than",
            Self::LessThanOrEqual => "less_than_or_equal",
            Self::GreaterThan => "greater_than",
            Self::GreaterThanOrEqual => "greater_than_or_equal",
            Self::NotEqual => "not_equal",
            Self::ArrayContains => "array_contains",
            Self::In => "equal_any",
            Self::NotIn => "not_equal_any",
            Self::ArrayContainsAny => "array_contains_any",
        }
    }

    pub fn as_wire(self) -> &'static str {
        match self {
            Self::Equal => "EQUAL",
            Self::LessThan => "LESS_THAN",
            Self::LessThanOrEqual => "LESS_THAN_OR_EQUAL",
            Self::GreaterThan => "GREATER_THAN",
            Self::GreaterThanOrEqual => "GREATER_THAN_OR_EQUAL",
            Self::NotEqual => "NOT_EQUAL",
            Self::ArrayContains => "ARRAY_CONTAINS",
            Self::In => "IN",
            Self::NotIn => "NOT_IN",
            Self::ArrayContainsAny => "ARRAY_CONTAINS_ANY",
        }
    }

    fn takes_list(self) -> bool {
        matches!(self, Self::In | Self::NotIn | Self::ArrayContainsAny)
    }

    fn is_inequality(self) -> bool {
        matches!(
            self,
            Self::LessThan
                | Self::LessThanOrEqual
                | Self::GreaterThan
                | Self::GreaterThanOrEqual
                | Self::NotEqual
                | Self::NotIn
        )
    }

    fn conflicts(self) -> &'static [Self] {
        match self {
            Self::NotEqual => &[Self::NotEqual, Self::NotIn],
            Self::ArrayContainsAny | Self::In => &[Self::NotIn],
            Self::NotIn => &[
                Self::ArrayContainsAny,
                Self::In,
                Self::NotIn,
                Self::NotEqual,
            ],
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    Asc,
    Desc,
}

impl Direction {
    pub fn as_client(self) -> &'static str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
        }
    }

    pub fn as_wire(self) -> &'static str {
        match self {
            Self::Asc => "ASCENDING",
            Self::Desc => "DESCENDING",
        }
    }

    fn reversed(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Filter {
    Field {
        field: FieldPath,
        op: WhereOp,
        value: Value,
    },
    And(Vec<Filter>),
    Or(Vec<Filter>),
}

impl Filter {
    pub fn field(
        field: impl IntoFieldPath,
        op: WhereOp,
        value: impl Into<Value>,
    ) -> Result<Self, FirebaseError> {
        Ok(Self::Field {
            field: field.into_field_path()?,
            op,
            value: value.into(),
        })
    }

    pub fn and(filters: impl Into<Vec<Self>>) -> Self {
        Self::And(filters.into())
    }

    pub fn or(filters: impl Into<Vec<Self>>) -> Self {
        Self::Or(filters.into())
    }
}

#[derive(Debug, Clone, PartialEq)]
struct FieldFilter {
    field: FieldPath,
    op: WhereOp,
    value: JsonValue,
}

impl FieldFilter {
    fn unary_op(&self) -> Option<&'static str> {
        let is_null = self.value.get("nullValue").is_some();
        let is_nan = self.value["doubleValue"] == "NaN";
        match self.op {
            WhereOp::Equal if is_null => Some("IS_NULL"),
            WhereOp::Equal if is_nan => Some("IS_NAN"),
            WhereOp::NotEqual if is_null => Some("IS_NOT_NULL"),
            WhereOp::NotEqual if is_nan => Some("IS_NOT_NAN"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum QueryFilter {
    Field(FieldFilter),
    Composite(&'static str, Vec<QueryFilter>),
}

impl QueryFilter {
    fn fields(filters: &[Self]) -> Vec<&FieldFilter> {
        filters
            .iter()
            .flat_map(|filter| match filter {
                Self::Field(field) => vec![field],
                Self::Composite(_, filters) => Self::fields(filters),
            })
            .collect()
    }

    fn to_wire(&self) -> JsonValue {
        match self {
            Self::Field(filter) => {
                let field = json!({ "fieldPath": filter.field.to_string() });
                match filter.unary_op() {
                    Some(op) => json!({ "unaryFilter": { "field": field, "op": op } }),
                    None => json!({ "fieldFilter": {
                        "field": field, "op": filter.op.as_wire(), "value": filter.value
                    } }),
                }
            }
            Self::Composite(op, filters) => composite(op, filters),
        }
    }
}

fn composite(op: &str, filters: &[QueryFilter]) -> JsonValue {
    match filters {
        [only] => only.to_wire(),
        filters => {
            let filters: Vec<JsonValue> = filters.iter().map(QueryFilter::to_wire).collect();
            json!({ "compositeFilter": { "op": op, "filters": filters } })
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Order {
    field: FieldPath,
    direction: Direction,
}

#[derive(Debug, Clone, PartialEq)]
struct Bound {
    values: Vec<JsonValue>,
    inclusive: bool,
}

#[derive(Clone, Copy)]
enum Edge {
    Start,
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    firestore: Firestore,
    parent: Vec<String>,
    collection_id: String,
    all_descendants: bool,
    filters: Vec<QueryFilter>,
    orders: Vec<Order>,
    limit: Option<u32>,
    limit_to_last: bool,
    start_at: Option<Bound>,
    end_at: Option<Bound>,
}

impl Query {
    pub(crate) fn of_collection(firestore: Firestore, path: &[String]) -> Self {
        let (collection_id, parent) = path
            .split_last()
            .map(|(last, parent)| (last.clone(), parent.to_vec()))
            .unwrap_or_default();
        Self {
            firestore,
            parent,
            collection_id,
            all_descendants: false,
            filters: Vec::new(),
            orders: Vec::new(),
            limit: None,
            limit_to_last: false,
            start_at: None,
            end_at: None,
        }
    }

    pub(crate) fn of_group(firestore: Firestore, collection_id: &str) -> Self {
        Self {
            all_descendants: true,
            ..Self::of_collection(firestore, &[collection_id.to_owned()])
        }
    }

    pub fn firestore(&self) -> &Firestore {
        &self.firestore
    }

    pub fn r#where(
        &self,
        field: impl IntoFieldPath,
        op: WhereOp,
        value: impl Into<Value>,
    ) -> Result<Self, FirebaseError> {
        self.where_filter(Filter::field(field, op, value)?)
    }

    pub fn where_filter(&self, filter: Filter) -> Result<Self, FirebaseError> {
        let added = self.filter_of(filter)?;
        if matches!(&added, QueryFilter::Composite(_, filters) if filters.is_empty()) {
            return Ok(self.clone());
        }
        let mut query = self.clone();
        query.filters.push(added);
        let fields = QueryFilter::fields(&query.filters);
        for (index, filter) in fields.iter().enumerate() {
            let clash = filter
                .op
                .conflicts()
                .iter()
                .find(|op| fields[..index].iter().any(|known| known.op == **op));
            if let Some(clash) = clash {
                return Err(invalid_argument(format!(
                    "a query cannot use `{}` and `{}` together",
                    filter.op.as_client(),
                    clash.as_client()
                )));
            }
        }
        Ok(query)
    }

    pub fn order_by(
        &self,
        field: impl IntoFieldPath,
        direction: Direction,
    ) -> Result<Self, FirebaseError> {
        if self.start_at.is_some() || self.end_at.is_some() {
            return Err(invalid_argument(
                "orderBy goes before startAt, startAfter, endBefore and endAt",
            ));
        }
        let mut query = self.clone();
        query.orders.push(Order {
            field: field.into_field_path()?,
            direction,
        });
        Ok(query)
    }

    pub fn limit(&self, count: u32) -> Result<Self, FirebaseError> {
        self.limited(count, false)
    }

    pub fn limit_to_last(&self, count: u32) -> Result<Self, FirebaseError> {
        self.limited(count, true)
    }

    pub fn start_at(&self, values: impl Into<Vec<Value>>) -> Result<Self, FirebaseError> {
        self.bounded(Edge::Start, true, values.into())
    }

    pub fn start_after(&self, values: impl Into<Vec<Value>>) -> Result<Self, FirebaseError> {
        self.bounded(Edge::Start, false, values.into())
    }

    pub fn end_at(&self, values: impl Into<Vec<Value>>) -> Result<Self, FirebaseError> {
        self.bounded(Edge::End, true, values.into())
    }

    pub fn end_before(&self, values: impl Into<Vec<Value>>) -> Result<Self, FirebaseError> {
        self.bounded(Edge::End, false, values.into())
    }

    pub fn start_at_document(&self, snapshot: &DocumentSnapshot) -> Result<Self, FirebaseError> {
        self.bounded_by_document(Edge::Start, true, snapshot)
    }

    pub fn start_after_document(&self, snapshot: &DocumentSnapshot) -> Result<Self, FirebaseError> {
        self.bounded_by_document(Edge::Start, false, snapshot)
    }

    pub fn end_at_document(&self, snapshot: &DocumentSnapshot) -> Result<Self, FirebaseError> {
        self.bounded_by_document(Edge::End, true, snapshot)
    }

    pub fn end_before_document(&self, snapshot: &DocumentSnapshot) -> Result<Self, FirebaseError> {
        self.bounded_by_document(Edge::End, false, snapshot)
    }

    pub fn with_converter<C>(&self, converter: C) -> WithConverter<Self, C> {
        WithConverter::new(self.clone(), converter)
    }

    pub async fn get(&self) -> Result<QuerySnapshot, FirebaseError> {
        if self.firestore.offline() {
            return self.get_from_cache().await;
        }
        match self.get_from_server().await {
            Err(error) if crate::queue::offline(&error) => {
                let cached = self.get_from_cache().await?;
                if cached.docs().is_empty() {
                    return Err(error);
                }
                Ok(cached)
            }
            result => result,
        }
    }

    pub async fn get_from_cache(&self) -> Result<QuerySnapshot, FirebaseError> {
        let docs = self.firestore.cached_query(&self.live_target()?)?;
        let changes = docs
            .iter()
            .enumerate()
            .map(|(index, doc)| LiveChange {
                change_type: DocumentChangeType::Added,
                doc: doc.clone(),
                old_index: None,
                new_index: Some(index),
            })
            .collect();
        let raised = Raised {
            id: 0,
            has_pending_writes: docs.iter().any(|doc| doc.pending),
            docs,
            changes,
            from_cache: true,
        };
        QuerySnapshot::from_live(self.clone(), &raised)
    }

    pub async fn get_from_server(&self) -> Result<QuerySnapshot, FirebaseError> {
        let structured = self.structured_query()?;
        let mut documents = self
            .firestore
            .run_structured_query(&self.parent, structured)
            .await?;
        if self.limit_to_last {
            documents.reverse();
        }
        Ok(QuerySnapshot::new(self.clone(), documents))
    }

    pub fn count(&self) -> AggregateQuery {
        self.aggregate([("count".to_owned(), AggregateField::Count)])
    }

    pub fn aggregate(
        &self,
        fields: impl IntoIterator<Item = (String, AggregateField)>,
    ) -> AggregateQuery {
        AggregateQuery::new(self.clone(), fields.into_iter().collect())
    }

    pub(crate) fn parent(&self) -> &[String] {
        &self.parent
    }

    pub(crate) fn live_target(&self) -> Result<LiveTarget, FirebaseError> {
        Ok(LiveTarget::Query {
            parent: self.parent.join("/"),
            query: self.structured_query()?,
            limit_to_last: self.limit_to_last,
        })
    }

    pub fn structured_query(&self) -> Result<JsonValue, FirebaseError> {
        if self.limit_to_last && self.orders.is_empty() {
            return Err(invalid_argument("limitToLast needs at least one orderBy"));
        }
        let mut from = Object::new();
        from.insert("collectionId".to_owned(), json!(self.collection_id));
        if self.all_descendants {
            from.insert("allDescendants".to_owned(), json!(true));
        }
        let mut query = Object::new();
        query.insert("from".to_owned(), json!([from]));
        if !self.filters.is_empty() {
            query.insert("where".to_owned(), composite("AND", &self.filters));
        }
        if !self.orders.is_empty() {
            let orders: Vec<JsonValue> = self
                .orders
                .iter()
                .map(|order| {
                    let direction = if self.limit_to_last {
                        order.direction.reversed()
                    } else {
                        order.direction
                    };
                    json!({
                        "field": { "fieldPath": order.field.to_string() },
                        "direction": direction.as_wire(),
                    })
                })
                .collect();
            query.insert("orderBy".to_owned(), json!(orders));
        }
        let (start, end) = if self.limit_to_last {
            (&self.end_at, &self.start_at)
        } else {
            (&self.start_at, &self.end_at)
        };
        if let Some(bound) = start {
            query.insert(
                "startAt".to_owned(),
                json!({ "values": bound.values, "before": bound.inclusive }),
            );
        }
        if let Some(bound) = end {
            query.insert(
                "endAt".to_owned(),
                json!({ "values": bound.values, "before": !bound.inclusive }),
            );
        }
        if let Some(limit) = self.limit {
            query.insert("limit".to_owned(), json!(limit));
        }
        Ok(JsonValue::Object(query))
    }

    fn filter_of(&self, filter: Filter) -> Result<QueryFilter, FirebaseError> {
        let all = |filters: Vec<Filter>| {
            filters
                .into_iter()
                .map(|filter| self.filter_of(filter))
                .collect::<Result<Vec<_>, _>>()
        };
        Ok(match filter {
            Filter::And(filters) => QueryFilter::Composite("AND", all(filters)?),
            Filter::Or(filters) => QueryFilter::Composite("OR", all(filters)?),
            Filter::Field { field, op, value } => {
                let value = self.filter_value(&field, op, &value)?;
                QueryFilter::Field(FieldFilter { field, op, value })
            }
        })
    }

    fn filter_value(
        &self,
        field: &FieldPath,
        op: WhereOp,
        value: &Value,
    ) -> Result<JsonValue, FirebaseError> {
        let is_id = field.is_document_id();
        let encode = |value: &Value| {
            if is_id {
                self.document_id_value(value)
            } else {
                encode_argument(value, Some(&self.firestore))
            }
        };
        if is_id && matches!(op, WhereOp::ArrayContains | WhereOp::ArrayContainsAny) {
            return Err(invalid_argument(format!(
                "a document id cannot be used with `{}`",
                op.as_client()
            )));
        }
        if !op.takes_list() {
            return encode(value);
        }
        let Value::Array(values) = value else {
            return Err(invalid_argument(format!(
                "`{}` needs an array value",
                op.as_client()
            )));
        };
        if values.is_empty() {
            return Err(invalid_argument(format!(
                "`{}` needs an array that is not empty",
                op.as_client()
            )));
        }
        let values: Vec<JsonValue> = values.iter().map(encode).collect::<Result<_, _>>()?;
        Ok(json!({ "arrayValue": { "values": values } }))
    }

    fn document_id_value(&self, value: &Value) -> Result<JsonValue, FirebaseError> {
        match value {
            Value::Reference(_) => encode_argument(value, Some(&self.firestore)),
            Value::String(id) if !id.is_empty() && (self.all_descendants || !id.contains('/')) => {
                let mut path = self.parent.join("/");
                if !self.all_descendants {
                    path = format!("{path}/{}", self.collection_id);
                }
                let reference = self.firestore.doc(&format!("{path}/{id}"))?;
                encode_argument(&reference.into(), Some(&self.firestore))
            }
            _ => Err(invalid_argument(
                "a document id in a query is a string without a slash, or a DocumentReference",
            )),
        }
    }

    fn limited(&self, count: u32, last: bool) -> Result<Self, FirebaseError> {
        if count == 0 {
            return Err(invalid_argument("limit must be at least 1"));
        }
        Ok(Self {
            limit: Some(count),
            limit_to_last: last,
            ..self.clone()
        })
    }

    fn bounded(
        &self,
        edge: Edge,
        inclusive: bool,
        values: Vec<Value>,
    ) -> Result<Self, FirebaseError> {
        if values.is_empty() {
            return Err(invalid_argument(
                "a cursor needs a document or at least one value",
            ));
        }
        if values.len() > self.orders.len() {
            return Err(invalid_argument(
                "a cursor has more values than the query has orderBy",
            ));
        }
        let values = values
            .iter()
            .zip(&self.orders)
            .map(|(value, order)| {
                if order.field.is_document_id() {
                    self.document_id_value(value)
                } else {
                    encode_argument(value, Some(&self.firestore))
                }
            })
            .collect::<Result<_, _>>()?;
        Ok(self.clone().with_bound(edge, Bound { values, inclusive }))
    }

    fn bounded_by_document(
        &self,
        edge: Edge,
        inclusive: bool,
        snapshot: &DocumentSnapshot,
    ) -> Result<Self, FirebaseError> {
        let mut query = self.clone();
        query.orders = self.normalized_orders();
        let values = query
            .orders
            .iter()
            .map(|order| snapshot.cursor_value(&order.field))
            .collect::<Result<_, _>>()?;
        Ok(query.with_bound(edge, Bound { values, inclusive }))
    }

    fn with_bound(mut self, edge: Edge, bound: Bound) -> Self {
        match edge {
            Edge::Start => self.start_at = Some(bound),
            Edge::End => self.end_at = Some(bound),
        }
        self
    }

    fn normalized_orders(&self) -> Vec<Order> {
        let mut orders = self.orders.clone();
        let direction = orders
            .last()
            .map(|order| order.direction)
            .unwrap_or_default();
        let mut unequal: Vec<&FieldPath> = QueryFilter::fields(&self.filters)
            .into_iter()
            .filter(|filter| filter.op.is_inequality() && !filter.field.is_document_id())
            .map(|filter| &filter.field)
            .collect();
        unequal.sort_by_key(|field| field.to_string());
        let id = FieldPath::document_id();
        for field in unequal.into_iter().chain([&id]) {
            if !orders.iter().any(|order| order.field == *field) {
                orders.push(Order {
                    field: field.clone(),
                    direction,
                });
            }
        }
        orders
    }
}

fn field_from_wire(reference: &JsonValue) -> Result<FieldPath, FirebaseError> {
    match reference["fieldPath"].as_str() {
        Some(path) if !path.is_empty() => FieldPath::new(split_server_path(path)),
        _ => Err(invalid_argument(
            "the saved query names a field without a path",
        )),
    }
}

fn unknown_filter() -> FirebaseError {
    invalid_argument("the saved query has a filter this client does not know")
}

fn filter_from_wire(filter: &JsonValue) -> Result<QueryFilter, FirebaseError> {
    if let Some(composite) = filter
        .get("compositeFilter")
        .filter(|inner| inner.is_object())
    {
        let op = if composite["op"] == "OR" { "OR" } else { "AND" };
        let filters = composite["filters"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(filter_from_wire)
            .collect::<Result<_, _>>()?;
        return Ok(QueryFilter::Composite(op, filters));
    }
    if let Some(field_filter) = filter.get("fieldFilter").filter(|inner| inner.is_object()) {
        let op = field_filter["op"].as_str().and_then(WhereOp::from_wire);
        let value = field_filter.get("value").filter(|value| value.is_object());
        let (Some(op), Some(value)) = (op, value) else {
            return Err(unknown_filter());
        };
        return Ok(QueryFilter::Field(FieldFilter {
            field: field_from_wire(&field_filter["field"])?,
            op,
            value: value.clone(),
        }));
    }
    if let Some(unary) = filter.get("unaryFilter").filter(|inner| inner.is_object()) {
        let (op, value) = match unary["op"].as_str() {
            Some("IS_NULL") => (WhereOp::Equal, json!({ "nullValue": null })),
            Some("IS_NAN") => (WhereOp::Equal, json!({ "doubleValue": "NaN" })),
            Some("IS_NOT_NULL") => (WhereOp::NotEqual, json!({ "nullValue": null })),
            Some("IS_NOT_NAN") => (WhereOp::NotEqual, json!({ "doubleValue": "NaN" })),
            _ => return Err(unknown_filter()),
        };
        return Ok(QueryFilter::Field(FieldFilter {
            field: field_from_wire(&unary["field"])?,
            op,
            value,
        }));
    }
    Err(unknown_filter())
}

fn bound_from_wire(bound: &JsonValue, start: bool) -> Option<Bound> {
    let values = bound["values"].as_array()?;
    let before = bound["before"] == true;
    Some(Bound {
        values: values
            .iter()
            .filter(|value| value.is_object())
            .cloned()
            .collect(),
        inclusive: if start { before } else { !before },
    })
}

fn condition_of(filter: &QueryFilter) -> Expression {
    match filter {
        QueryFilter::Field(filter) => Expression::function(
            filter.op.pipeline_function(),
            vec![
                Expression::field(&filter.field),
                constant_of(filter.value.clone()),
            ],
        ),
        QueryFilter::Composite(op, filters) => {
            let mut inner: Vec<Expression> = filters.iter().map(condition_of).collect();
            if inner.len() == 1 {
                return inner.remove(0);
            }
            let name = if *op == "OR" { "or" } else { "and" };
            Expression::function(name, inner)
        }
    }
}

impl Query {
    pub(crate) fn from_wire(
        firestore: Firestore,
        parent: Vec<String>,
        query: &JsonValue,
        limit_to_last: bool,
    ) -> Result<Self, FirebaseError> {
        let Some(collection_id) = query["from"][0]["collectionId"]
            .as_str()
            .filter(|id| !id.is_empty())
        else {
            return Err(invalid_argument("the saved query has no collection"));
        };
        let filters = match query.get("where") {
            None => Vec::new(),
            Some(filter) => match filter_from_wire(filter)? {
                QueryFilter::Composite("AND", filters) => filters,
                other => vec![other],
            },
        };
        let mut orders = Vec::new();
        for order in query["orderBy"].as_array().map_or(&[][..], Vec::as_slice) {
            let direction = if order["direction"] == "DESCENDING" {
                Direction::Desc
            } else {
                Direction::Asc
            };
            orders.push(Order {
                field: field_from_wire(&order["field"])?,
                direction,
            });
        }
        let raw_limit = match &query["limit"] {
            JsonValue::Object(limit) => limit.get("value").cloned().unwrap_or_default(),
            other => other.clone(),
        };
        let limit = match raw_limit {
            JsonValue::Null => None,
            other => Some(
                other
                    .as_u64()
                    .and_then(|limit| u32::try_from(limit).ok())
                    .filter(|limit| *limit > 0)
                    .ok_or_else(|| invalid_argument("the saved query has a bad limit"))?,
            ),
        };
        Ok(Self {
            firestore,
            parent,
            collection_id: collection_id.to_owned(),
            all_descendants: query["from"][0]["allDescendants"] == true,
            filters,
            orders,
            limit,
            limit_to_last: limit_to_last && limit.is_some(),
            start_at: bound_from_wire(&query["startAt"], true),
            end_at: bound_from_wire(&query["endAt"], false),
        })
    }

    pub(crate) fn to_pipeline(&self, source: &PipelineSource) -> Result<Pipeline, FirebaseError> {
        if self.start_at.is_some() || self.end_at.is_some() {
            return Err(invalid_argument(
                "a pipeline cannot start from a query with cursors",
            ));
        }
        let mut pipeline = if self.all_descendants {
            source.collection_group(&self.collection_id)?
        } else {
            let mut path = self.parent.clone();
            path.push(self.collection_id.clone());
            source.collection(&path.join("/"))?
        };
        let mut wanted: Vec<Expression> = self.filters.iter().map(condition_of).collect();
        for order in &self.orders {
            if !order.field.is_document_id() {
                wanted.push(exists(Expression::field(&order.field)));
            }
        }
        if let Some(condition) = conditions(wanted) {
            pipeline = pipeline.r#where(condition);
        }
        let orders = self.normalized_orders();
        let sorted = |flip: bool| {
            orders
                .iter()
                .map(|order| {
                    let field = Expression::field(&order.field);
                    if (order.direction == Direction::Desc) != flip {
                        field.descending()
                    } else {
                        field.ascending()
                    }
                })
                .collect::<Vec<_>>()
        };
        Ok(match self.limit {
            None => pipeline.sort(sorted(false)),
            Some(limit) if !self.limit_to_last => pipeline.sort(sorted(false)).limit(limit),
            Some(limit) => pipeline.sort(sorted(true)).limit(limit).sort(sorted(false)),
        })
    }
}
