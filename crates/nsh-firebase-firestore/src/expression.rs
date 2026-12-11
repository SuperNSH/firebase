use std::collections::BTreeSet;

use nsh_firebase_core::FirebaseError;
use serde_json::{Value as JsonValue, json};

use crate::{
    codec::encode_argument,
    field_path::{FieldPath, IntoFieldPath},
    firestore::Firestore,
    reference::DocumentReference,
    value::{Bytes, Fields, GeoPoint, Timestamp, Value, VectorValue},
    wire::{Object, invalid_argument},
};

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Field(FieldPath),
    Constant(Value),
    Wire(JsonValue),
    Variable(String),
    Function(String, Vec<Expression>),
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expression {
    node: Node,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AggregateFunction {
    name: String,
    args: Vec<Expression>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AliasedExpression {
    pub(crate) expression: Expression,
    pub(crate) alias: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AliasedAggregate {
    pub(crate) aggregate: AggregateFunction,
    pub(crate) alias: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ordering {
    expression: Expression,
    direction: SortDirection,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Selectable {
    Field(String),
    Expression(Expression),
    Aliased(AliasedExpression),
}

pub trait IntoExpression {
    fn into_expression(self) -> Expression;
}

pub trait IntoSubject {
    fn into_subject(self) -> Expression;
}

pub trait IntoArguments {
    fn into_arguments(self) -> Vec<Expression>;
}

impl IntoExpression for Expression {
    fn into_expression(self) -> Expression {
        self
    }
}

macro_rules! constants {
    ($($from:ty),* $(,)?) => {
        $(
            impl IntoExpression for $from {
                fn into_expression(self) -> Expression {
                    Expression::constant(Value::from(self))
                }
            }

            impl IntoArguments for $from {
                fn into_arguments(self) -> Vec<Expression> {
                    vec![self.into_expression()]
                }
            }
        )*
    };
}

constants!(
    bool,
    i32,
    u32,
    i64,
    f64,
    &str,
    String,
    Timestamp,
    GeoPoint,
    Bytes,
    VectorValue,
    DocumentReference,
    Fields,
);

impl IntoExpression for Value {
    fn into_expression(self) -> Expression {
        Expression::constant(self)
    }
}

impl<V: Into<Value>> IntoExpression for Vec<V> {
    fn into_expression(self) -> Expression {
        Expression::constant(Value::from(self))
    }
}

impl IntoArguments for Expression {
    fn into_arguments(self) -> Vec<Expression> {
        vec![self]
    }
}

impl IntoArguments for Value {
    fn into_arguments(self) -> Vec<Expression> {
        vec![self.into_expression()]
    }
}

impl<V: Into<Value>> IntoArguments for Vec<V> {
    fn into_arguments(self) -> Vec<Expression> {
        vec![self.into_expression()]
    }
}

impl IntoArguments for () {
    fn into_arguments(self) -> Vec<Expression> {
        Vec::new()
    }
}

impl<A: IntoExpression, B: IntoExpression> IntoArguments for (A, B) {
    fn into_arguments(self) -> Vec<Expression> {
        vec![self.0.into_expression(), self.1.into_expression()]
    }
}

impl<A: IntoExpression, B: IntoExpression, C: IntoExpression> IntoArguments for (A, B, C) {
    fn into_arguments(self) -> Vec<Expression> {
        vec![
            self.0.into_expression(),
            self.1.into_expression(),
            self.2.into_expression(),
        ]
    }
}

impl IntoSubject for Expression {
    fn into_subject(self) -> Expression {
        self
    }
}

impl IntoSubject for &str {
    fn into_subject(self) -> Expression {
        Expression::field(self)
    }
}

impl IntoSubject for String {
    fn into_subject(self) -> Expression {
        Expression::field(self.as_str())
    }
}

impl IntoSubject for FieldPath {
    fn into_subject(self) -> Expression {
        Expression::field(self)
    }
}

impl From<&str> for Selectable {
    fn from(path: &str) -> Self {
        Self::Field(path.to_owned())
    }
}

impl From<String> for Selectable {
    fn from(path: String) -> Self {
        Self::Field(path)
    }
}

impl From<Expression> for Selectable {
    fn from(expression: Expression) -> Self {
        Self::Expression(expression)
    }
}

impl From<AliasedExpression> for Selectable {
    fn from(aliased: AliasedExpression) -> Self {
        Self::Aliased(aliased)
    }
}

impl Selectable {
    pub(crate) fn aliased(self) -> AliasedExpression {
        match self {
            Self::Aliased(aliased) => aliased,
            Self::Field(path) => Expression::field(path.as_str()).aliased_by_name(),
            Self::Expression(expression) => expression.aliased_by_name(),
        }
    }
}

impl Expression {
    fn of(node: Node) -> Self {
        Self { node }
    }

    pub fn field(path: impl IntoFieldPath) -> Self {
        match path.into_field_path() {
            Ok(path) => Self::of(Node::Field(path)),
            Err(error) => Self::of(Node::Invalid(error.message)),
        }
    }

    pub fn constant(value: impl Into<Value>) -> Self {
        Self::of(Node::Constant(value.into()))
    }

    pub fn variable(name: &str) -> Self {
        if name.is_empty() {
            return Self::of(Node::Invalid("a pipeline variable needs a name".to_owned()));
        }
        Self::of(Node::Variable(name.to_owned()))
    }

    pub fn function(name: &str, args: Vec<Expression>) -> Self {
        Self::of(Node::Function(name.to_owned(), args))
    }

    pub(crate) fn wire(wire: JsonValue) -> Self {
        Self::of(Node::Wire(wire))
    }

    fn aliased_by_name(self) -> AliasedExpression {
        let alias = match &self.node {
            Node::Field(path) => path.to_string(),
            _ => String::new(),
        };
        AliasedExpression {
            expression: self,
            alias,
        }
    }

    pub(crate) fn to_wire(&self, firestore: &Firestore) -> Result<JsonValue, FirebaseError> {
        match &self.node {
            Node::Field(path) => Ok(json!({ "fieldReferenceValue": path.to_string() })),
            Node::Constant(value) => encode_argument(value, Some(firestore)),
            Node::Wire(wire) => Ok(wire.clone()),
            Node::Variable(name) => Ok(json!({ "variableReferenceValue": name })),
            Node::Function(name, args) => function_wire(name, args, firestore),
            Node::Invalid(message) => Err(invalid_argument(message.clone())),
        }
    }

    pub fn r#as(self, alias: &str) -> AliasedExpression {
        AliasedExpression {
            expression: self,
            alias: alias.to_owned(),
        }
    }

    pub fn ascending(self) -> Ordering {
        Ordering {
            expression: self,
            direction: SortDirection::Ascending,
        }
    }

    pub fn descending(self) -> Ordering {
        Ordering {
            expression: self,
            direction: SortDirection::Descending,
        }
    }

    fn with(self, name: &str, others: Vec<Expression>) -> Expression {
        let mut args = vec![self];
        args.extend(others);
        Expression::function(name, args)
    }

    pub fn equal(self, other: impl IntoExpression) -> Expression {
        self.with("equal", vec![other.into_expression()])
    }

    pub fn not_equal(self, other: impl IntoExpression) -> Expression {
        self.with("not_equal", vec![other.into_expression()])
    }

    pub fn greater_than(self, other: impl IntoExpression) -> Expression {
        self.with("greater_than", vec![other.into_expression()])
    }

    pub fn greater_than_or_equal(self, other: impl IntoExpression) -> Expression {
        self.with("greater_than_or_equal", vec![other.into_expression()])
    }

    pub fn less_than(self, other: impl IntoExpression) -> Expression {
        self.with("less_than", vec![other.into_expression()])
    }

    pub fn less_than_or_equal(self, other: impl IntoExpression) -> Expression {
        self.with("less_than_or_equal", vec![other.into_expression()])
    }

    pub fn equal_any(self, values: impl IntoExpression) -> Expression {
        self.with("equal_any", vec![values.into_expression()])
    }

    pub fn not_equal_any(self, values: impl IntoExpression) -> Expression {
        self.with("not_equal_any", vec![values.into_expression()])
    }

    pub fn array_contains(self, value: impl IntoExpression) -> Expression {
        self.with("array_contains", vec![value.into_expression()])
    }

    pub fn exists(self) -> Expression {
        self.with("exists", Vec::new())
    }

    pub fn is_absent(self) -> Expression {
        self.with("is_absent", Vec::new())
    }

    pub fn subtract(self, other: impl IntoExpression) -> Expression {
        self.with("subtract", vec![other.into_expression()])
    }

    pub fn multiply(self, other: impl IntoExpression) -> Expression {
        self.with("multiply", vec![other.into_expression()])
    }

    pub fn divide(self, other: impl IntoExpression) -> Expression {
        self.with("divide", vec![other.into_expression()])
    }

    pub fn and(self, other: Expression) -> Expression {
        self.with("and", vec![other])
    }

    pub fn or(self, other: Expression) -> Expression {
        self.with("or", vec![other])
    }

    pub fn count_if(self) -> AggregateFunction {
        AggregateFunction::new("count_if", vec![self])
    }

    pub fn sum(self) -> AggregateFunction {
        AggregateFunction::new("sum", vec![self])
    }

    pub fn average(self) -> AggregateFunction {
        AggregateFunction::new("average", vec![self])
    }

    pub fn count(self) -> AggregateFunction {
        AggregateFunction::new("count", vec![self])
    }

    pub fn minimum(self) -> AggregateFunction {
        AggregateFunction::new("minimum", vec![self])
    }

    pub fn maximum(self) -> AggregateFunction {
        AggregateFunction::new("maximum", vec![self])
    }
}

fn function_wire(
    name: &str,
    args: &[Expression],
    firestore: &Firestore,
) -> Result<JsonValue, FirebaseError> {
    let args = args
        .iter()
        .map(|arg| arg.to_wire(firestore))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({ "functionValue": { "name": name, "args": args } }))
}

impl AggregateFunction {
    pub fn new(name: &str, args: Vec<Expression>) -> Self {
        Self {
            name: name.to_owned(),
            args,
        }
    }

    pub fn r#as(self, alias: &str) -> AliasedAggregate {
        AliasedAggregate {
            aggregate: self,
            alias: alias.to_owned(),
        }
    }

    pub(crate) fn to_wire(&self, firestore: &Firestore) -> Result<JsonValue, FirebaseError> {
        function_wire(&self.name, &self.args, firestore)
    }
}

impl Ordering {
    pub(crate) fn to_wire(&self, firestore: &Firestore) -> Result<JsonValue, FirebaseError> {
        let direction = match self.direction {
            SortDirection::Ascending => "ascending",
            SortDirection::Descending => "descending",
        };
        Ok(json!({ "mapValue": { "fields": {
            "direction": { "stringValue": direction },
            "expression": self.expression.to_wire(firestore)?,
        } } }))
    }
}

pub(crate) enum Aliased<'a> {
    Expression(&'a AliasedExpression),
    Aggregate(&'a AliasedAggregate),
}

pub(crate) fn aliased_map(
    entries: &[Aliased],
    firestore: &Firestore,
) -> Result<JsonValue, FirebaseError> {
    let mut fields = Object::new();
    let mut seen = BTreeSet::new();
    for entry in entries {
        let (alias, wire) = match entry {
            Aliased::Expression(aliased) => {
                (&aliased.alias, aliased.expression.to_wire(firestore)?)
            }
            Aliased::Aggregate(aliased) => (&aliased.alias, aliased.aggregate.to_wire(firestore)?),
        };
        if alias.is_empty() {
            return Err(invalid_argument(
                "a selection is a field name, a Field or an aliased expression",
            ));
        }
        if !seen.insert(alias.clone()) {
            return Err(invalid_argument(format!(
                "the alias `{alias}` is used twice"
            )));
        }
        fields.insert(alias.clone(), wire);
    }
    Ok(json!({ "mapValue": { "fields": fields } }))
}
