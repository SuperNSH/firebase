use nsh_firebase_core::FirebaseError;
use serde_json::{Value as JsonValue, json};

use crate::{
    codec::decode_fields,
    expression::{
        Aliased, AliasedAggregate, AliasedExpression, Expression, IntoSubject, Ordering,
        Selectable, aliased_map,
    },
    field_path::IntoFieldPath,
    firestore::Firestore,
    query::Query,
    reference::DocumentReference,
    value::{Fields, Timestamp, Value},
    wire::{Object, invalid_argument, invalid_response, path_from_name, split_collection_path},
};

#[derive(Debug, Clone, PartialEq)]
enum Argument {
    Expression(Expression),
    Ordering(Ordering),
    Expressions(Vec<AliasedExpression>),
    Aggregates(Vec<AliasedAggregate>),
    Wire(JsonValue),
    Pipeline(Box<Pipeline>),
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq)]
struct Stage {
    name: String,
    args: Vec<Argument>,
    options: Vec<(String, Argument)>,
}

fn stage(name: &str, args: Vec<Argument>) -> Stage {
    Stage {
        name: name.to_owned(),
        args,
        options: Vec::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistanceMeasure {
    Euclidean,
    Cosine,
    DotProduct,
}

impl DistanceMeasure {
    fn as_wire(self) -> &'static str {
        match self {
            Self::Euclidean => "euclidean",
            Self::Cosine => "cosine",
            Self::DotProduct => "dot_product",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FindNearestOptions {
    pub field: String,
    pub vector_value: Value,
    pub distance_measure: DistanceMeasure,
    pub limit: Option<u32>,
    pub distance_field: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SampleOptions {
    Documents(u32),
    Percentage(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchOptions {
    pub query: Expression,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AggregateOptions {
    pub accumulators: Vec<AliasedAggregate>,
    pub groups: Vec<Selectable>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PipelineExecuteOptions {
    pub index_mode: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pipeline {
    firestore: Firestore,
    stages: Vec<Stage>,
}

impl Pipeline {
    fn with(&self, next: Stage) -> Self {
        let mut stages = self.stages.clone();
        stages.push(next);
        Self {
            firestore: self.firestore.clone(),
            stages,
        }
    }

    pub fn firestore(&self) -> &Firestore {
        &self.firestore
    }

    pub fn r#where(&self, condition: Expression) -> Self {
        self.with(stage("where", vec![Argument::Expression(condition)]))
    }

    pub fn select<S: Into<Selectable>>(&self, selections: impl IntoIterator<Item = S>) -> Self {
        let aliased = selections
            .into_iter()
            .map(|selection| Selectable::aliased(selection.into()));
        self.with(stage(
            "select",
            vec![Argument::Expressions(aliased.collect())],
        ))
    }

    pub fn add_fields(&self, fields: impl IntoIterator<Item = AliasedExpression>) -> Self {
        let fields = fields.into_iter().collect();
        self.with(stage("add_fields", vec![Argument::Expressions(fields)]))
    }

    pub fn remove_fields<S: IntoSubject>(&self, fields: impl IntoIterator<Item = S>) -> Self {
        let fields = fields
            .into_iter()
            .map(|field| Argument::Expression(field.into_subject()))
            .collect();
        self.with(stage("remove_fields", fields))
    }

    pub fn sort(&self, orderings: impl IntoIterator<Item = Ordering>) -> Self {
        let orderings: Vec<Argument> = orderings.into_iter().map(Argument::Ordering).collect();
        if orderings.is_empty() {
            let invalid = Argument::Invalid("sort needs at least one ordering".to_owned());
            return self.with(stage("sort", vec![invalid]));
        }
        self.with(stage("sort", orderings))
    }

    pub fn limit(&self, limit: u32) -> Self {
        self.with(stage(
            "limit",
            vec![Argument::Wire(json!({ "integerValue": limit.to_string() }))],
        ))
    }

    pub fn offset(&self, offset: u32) -> Self {
        self.with(stage(
            "offset",
            vec![Argument::Wire(
                json!({ "integerValue": offset.to_string() }),
            )],
        ))
    }

    pub fn aggregate(&self, accumulators: impl IntoIterator<Item = AliasedAggregate>) -> Self {
        self.aggregate_with(AggregateOptions {
            accumulators: accumulators.into_iter().collect(),
            groups: Vec::new(),
        })
    }

    pub fn aggregate_with(&self, options: AggregateOptions) -> Self {
        let groups = options
            .groups
            .into_iter()
            .map(Selectable::aliased)
            .collect();
        self.with(stage(
            "aggregate",
            vec![
                Argument::Aggregates(options.accumulators),
                Argument::Expressions(groups),
            ],
        ))
    }

    pub fn distinct<S: Into<Selectable>>(&self, groups: impl IntoIterator<Item = S>) -> Self {
        let groups = groups
            .into_iter()
            .map(|group| Selectable::aliased(group.into()));
        self.with(stage(
            "distinct",
            vec![Argument::Expressions(groups.collect())],
        ))
    }

    pub fn find_nearest(&self, options: FindNearestOptions) -> Self {
        let mut next = stage(
            "find_nearest",
            vec![
                Argument::Expression(Expression::field(options.field.as_str())),
                Argument::Expression(Expression::constant(options.vector_value)),
                Argument::Wire(json!({ "stringValue": options.distance_measure.as_wire() })),
            ],
        );
        if let Some(limit) = options.limit {
            let limit = Argument::Wire(json!({ "integerValue": limit.to_string() }));
            next.options.push(("limit".to_owned(), limit));
        }
        if let Some(field) = options.distance_field {
            let field = Argument::Expression(Expression::field(field.as_str()));
            next.options.push(("distance_field".to_owned(), field));
        }
        self.with(next)
    }

    pub fn search(&self, options: SearchOptions) -> Self {
        let mut next = stage("search", Vec::new());
        next.options
            .push(("query".to_owned(), Argument::Expression(options.query)));
        self.with(next)
    }

    pub fn define(&self, variables: impl IntoIterator<Item = AliasedExpression>) -> Self {
        let variables = variables.into_iter().collect();
        self.with(stage("define", vec![Argument::Expressions(variables)]))
    }

    pub fn replace_with(&self, value: impl IntoSubject) -> Self {
        let mode = Argument::Wire(json!({ "stringValue": "full_replace" }));
        self.with(stage(
            "replace_with",
            vec![Argument::Expression(value.into_subject()), mode],
        ))
    }

    pub fn sample(&self, options: SampleOptions) -> Self {
        let args = match options {
            SampleOptions::Documents(count) => vec![
                Argument::Wire(json!({ "integerValue": count.to_string() })),
                Argument::Wire(json!({ "stringValue": "documents" })),
            ],
            SampleOptions::Percentage(rate) if (0.0..=1.0).contains(&rate) => vec![
                Argument::Wire(json!({ "doubleValue": rate })),
                Argument::Wire(json!({ "stringValue": "percent" })),
            ],
            SampleOptions::Percentage(_) => vec![Argument::Invalid(
                "a sample percentage is from 0 to 1".to_owned(),
            )],
        };
        self.with(stage("sample", args))
    }

    pub fn union(&self, other: &Pipeline) -> Self {
        if other.firestore != self.firestore {
            let invalid = Argument::Invalid("a union joins pipelines of one Firestore".to_owned());
            return self.with(stage("union", vec![invalid]));
        }
        self.with(stage(
            "union",
            vec![Argument::Pipeline(Box::new(other.clone()))],
        ))
    }

    pub fn unnest(&self, selectable: impl Into<Selectable>, index_field: Option<&str>) -> Self {
        let aliased = Selectable::aliased(selectable.into());
        let mut next = stage(
            "unnest",
            vec![
                Argument::Expression(aliased.expression),
                Argument::Expression(Expression::field(aliased.alias.as_str())),
            ],
        );
        if let Some(index) = index_field {
            let index = Argument::Expression(Expression::field(index));
            next.options.push(("index_field".to_owned(), index));
        }
        self.with(next)
    }

    pub fn raw_stage(
        &self,
        name: &str,
        params: impl IntoIterator<Item = Expression>,
        options: impl IntoIterator<Item = (String, Expression)>,
    ) -> Self {
        let mut next = stage(name, params.into_iter().map(Argument::Expression).collect());
        if name.is_empty() {
            next.args = vec![Argument::Invalid("a raw stage needs a name".to_owned())];
        }
        next.options = options
            .into_iter()
            .map(|(key, value)| (key, Argument::Expression(value)))
            .collect();
        self.with(next)
    }

    fn wire(&self, firestore: &Firestore) -> Result<JsonValue, FirebaseError> {
        let mut stages = Vec::new();
        for Stage {
            name,
            args,
            options,
        } in &self.stages
        {
            let args = args
                .iter()
                .map(|argument| argument_wire(argument, firestore))
                .collect::<Result<Vec<_>, _>>()?;
            let mut encoded = json!({ "name": name, "args": args });
            if !options.is_empty() {
                let mut fields = Object::new();
                for (key, argument) in options {
                    fields.insert(key.clone(), argument_wire(argument, firestore)?);
                }
                encoded["options"] = JsonValue::Object(fields);
            }
            stages.push(encoded);
        }
        Ok(json!({ "stages": stages }))
    }

    pub fn to_request(&self, options: &PipelineExecuteOptions) -> Result<JsonValue, FirebaseError> {
        let mut structured = json!({ "pipeline": self.wire(&self.firestore)? });
        if let Some(mode) = &options.index_mode {
            structured["options"] = json!({ "index_mode": { "stringValue": mode } });
        }
        Ok(json!({ "structuredPipeline": structured }))
    }

    pub async fn execute(&self) -> Result<PipelineSnapshot, FirebaseError> {
        self.execute_with(&PipelineExecuteOptions::default()).await
    }

    pub async fn execute_with(
        &self,
        options: &PipelineExecuteOptions,
    ) -> Result<PipelineSnapshot, FirebaseError> {
        let body = self.to_request(options)?;
        let items = self.firestore.execute_pipeline(body).await?;
        PipelineSnapshot::from_response(self, &items)
    }
}

fn argument_wire(argument: &Argument, firestore: &Firestore) -> Result<JsonValue, FirebaseError> {
    match argument {
        Argument::Expression(expression) => expression.to_wire(firestore),
        Argument::Ordering(ordering) => ordering.to_wire(firestore),
        Argument::Expressions(entries) => {
            let entries: Vec<Aliased> = entries.iter().map(Aliased::Expression).collect();
            aliased_map(&entries, firestore)
        }
        Argument::Aggregates(entries) => {
            let entries: Vec<Aliased> = entries.iter().map(Aliased::Aggregate).collect();
            aliased_map(&entries, firestore)
        }
        Argument::Wire(wire) => Ok(wire.clone()),
        Argument::Pipeline(pipeline) => Ok(json!({ "pipelineValue": pipeline.wire(firestore)? })),
        Argument::Invalid(message) => Err(invalid_argument(message.clone())),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PipelineSource {
    firestore: Firestore,
}

impl PipelineSource {
    pub(crate) fn new(firestore: Firestore) -> Self {
        Self { firestore }
    }

    fn start(&self, first: Stage) -> Result<Pipeline, FirebaseError> {
        self.firestore.assert_running()?;
        Ok(Pipeline {
            firestore: self.firestore.clone(),
            stages: vec![first],
        })
    }

    pub fn collection(&self, path: &str) -> Result<Pipeline, FirebaseError> {
        let segments = split_collection_path(path)?;
        let reference = json!({ "referenceValue": format!("/{}", segments.join("/")) });
        self.start(stage("collection", vec![Argument::Wire(reference)]))
    }

    pub fn collection_group(&self, collection_id: &str) -> Result<Pipeline, FirebaseError> {
        if collection_id.is_empty() || collection_id.contains('/') {
            return Err(invalid_argument(
                "a collection group is named by one collection id, without a slash",
            ));
        }
        let args = vec![
            Argument::Wire(json!({ "referenceValue": "" })),
            Argument::Wire(json!({ "stringValue": collection_id })),
        ];
        self.start(stage("collection_group", args))
    }

    pub fn database(&self) -> Result<Pipeline, FirebaseError> {
        self.start(stage("database", Vec::new()))
    }

    pub fn documents(&self, documents: &[DocumentReference]) -> Result<Pipeline, FirebaseError> {
        if documents.is_empty() {
            return Err(invalid_argument(
                "a documents source needs at least one document",
            ));
        }
        let mut references = Vec::new();
        for document in documents {
            if *document.firestore() != self.firestore {
                return Err(invalid_argument("the document is in another Firestore"));
            }
            let reference = json!({ "referenceValue": format!("/{}", document.path()) });
            references.push(Argument::Wire(reference));
        }
        self.start(stage("documents", references))
    }

    pub fn create_from(&self, query: &Query) -> Result<Pipeline, FirebaseError> {
        if *query.firestore() != self.firestore {
            return Err(invalid_argument("the query is in another Firestore"));
        }
        query.to_pipeline(self)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PipelineResult {
    reference: Option<DocumentReference>,
    fields: Fields,
    create_time: Option<Timestamp>,
    update_time: Option<Timestamp>,
}

impl PipelineResult {
    pub fn reference(&self) -> Option<&DocumentReference> {
        self.reference.as_ref()
    }

    pub fn id(&self) -> Option<&str> {
        self.reference.as_ref().map(DocumentReference::id)
    }

    pub fn data(&self) -> &Fields {
        &self.fields
    }

    pub fn get(&self, field: impl IntoFieldPath) -> Result<Option<&Value>, FirebaseError> {
        let path = field.into_field_path()?;
        let Some((last, parents)) = path.segments().split_last() else {
            return Ok(None);
        };
        let mut fields = &self.fields;
        for segment in parents {
            match fields.get(segment) {
                Some(Value::Map(inner)) => fields = inner,
                _ => return Ok(None),
            }
        }
        Ok(fields.get(last))
    }

    pub fn create_time(&self) -> Option<Timestamp> {
        self.create_time
    }

    pub fn update_time(&self) -> Option<Timestamp> {
        self.update_time
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PipelineSnapshot {
    results: Vec<PipelineResult>,
    execution_time: Option<Timestamp>,
}

fn time(value: &JsonValue) -> Result<Option<Timestamp>, FirebaseError> {
    value.as_str().map(Timestamp::from_wire).transpose()
}

impl PipelineSnapshot {
    pub fn from_response(pipeline: &Pipeline, items: &[JsonValue]) -> Result<Self, FirebaseError> {
        let firestore = &pipeline.firestore;
        let mut results = Vec::new();
        let mut execution_time = None;
        for item in items.iter().filter(|item| item.is_object()) {
            if let Some(time) = time(&item["executionTime"])? {
                execution_time = Some(time);
            }
            let Some(listed) = item.get("results") else {
                continue;
            };
            let Some(listed) = listed.as_array() else {
                return Err(invalid_response(
                    "the pipeline answered with results that are not a list",
                ));
            };
            for result in listed {
                if !result.is_object() {
                    return Err(invalid_response("a pipeline result is not an object"));
                }
                let fields = match result.get("fields") {
                    None => Fields::new(),
                    Some(fields) if fields.is_object() => decode_fields(fields, firestore)?,
                    Some(_) => {
                        return Err(invalid_response(
                            "a pipeline result has fields that are not an object",
                        ));
                    }
                };
                let reference = match result["name"].as_str() {
                    Some(name) => Some(DocumentReference::new(
                        firestore.clone(),
                        path_from_name(Some(name))?,
                    )),
                    None => None,
                };
                results.push(PipelineResult {
                    reference,
                    fields,
                    create_time: time(&result["createTime"])?,
                    update_time: time(&result["updateTime"])?,
                });
            }
        }
        Ok(Self {
            results,
            execution_time,
        })
    }

    pub fn results(&self) -> &[PipelineResult] {
        &self.results
    }

    pub fn execution_time(&self) -> Option<Timestamp> {
        self.execution_time
    }
}

pub(crate) fn exists(field: impl IntoSubject) -> Expression {
    Expression::function("exists", vec![field.into_subject()])
}

pub(crate) fn constant_of(wire: JsonValue) -> Expression {
    Expression::wire(wire)
}

pub(crate) fn conditions(mut conditions: Vec<Expression>) -> Option<Expression> {
    match conditions.len() {
        0 => None,
        1 => conditions.pop(),
        _ => Some(Expression::function("and", conditions)),
    }
}
