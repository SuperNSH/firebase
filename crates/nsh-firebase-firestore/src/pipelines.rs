use crate::expression::{
    AggregateFunction, Expression, IntoArguments, IntoExpression, IntoSubject, Ordering,
};
use crate::field_path::IntoFieldPath;

macro_rules! nullary {
    ($($name:ident => $wire:literal),* $(,)?) => {
        $(pub fn $name() -> Expression {
            Expression::function($wire, Vec::new())
        })*
    };
}

macro_rules! unary {
    ($($name:ident => $wire:literal),* $(,)?) => {
        $(pub fn $name(subject: impl IntoSubject) -> Expression {
            Expression::function($wire, vec![subject.into_subject()])
        })*
    };
}

macro_rules! with_arguments {
    ($($name:ident => $wire:literal),* $(,)?) => {
        $(pub fn $name(subject: impl IntoSubject, arguments: impl IntoArguments) -> Expression {
            let mut args = vec![subject.into_subject()];
            args.extend(arguments.into_arguments());
            Expression::function($wire, args)
        })*
    };
}

macro_rules! variadic {
    ($($name:ident => $wire:literal),* $(,)?) => {
        $(pub fn $name(items: impl IntoIterator<Item = Expression>) -> Expression {
            Expression::function($wire, items.into_iter().collect())
        })*
    };
}

macro_rules! aggregates {
    ($($name:ident => $wire:literal),* $(,)?) => {
        $(pub fn $name(subject: impl IntoSubject) -> AggregateFunction {
            AggregateFunction::new($wire, vec![subject.into_subject()])
        })*
    };
}

pub fn field(path: impl IntoFieldPath) -> Expression {
    Expression::field(path)
}

pub fn constant(value: impl IntoExpression) -> Expression {
    value.into_expression()
}

pub fn variable(name: &str) -> Expression {
    Expression::variable(name)
}

pub fn array(items: impl IntoIterator<Item = Expression>) -> Expression {
    Expression::function("array", items.into_iter().collect())
}

pub fn map<K: Into<String>>(entries: impl IntoIterator<Item = (K, Expression)>) -> Expression {
    let args = entries
        .into_iter()
        .flat_map(|(key, value)| [Expression::constant(key.into()), value])
        .collect();
    Expression::function("map", args)
}

pub fn document_matches(query: impl IntoExpression) -> Expression {
    Expression::function("document_matches", vec![query.into_expression()])
}

pub fn ascending(subject: impl IntoSubject) -> Ordering {
    subject.into_subject().ascending()
}

pub fn descending(subject: impl IntoSubject) -> Ordering {
    subject.into_subject().descending()
}

pub fn count_all() -> AggregateFunction {
    AggregateFunction::new("count", Vec::new())
}

nullary! {
    current_document => "current_document",
    current_timestamp => "current_timestamp",
    rand => "rand",
    score => "score",
}

unary! {
    abs => "abs",
    array_first => "array_first",
    array_last => "array_last",
    array_length => "array_length",
    array_maximum => "array_maximum",
    array_minimum => "array_minimum",
    array_sum => "array_sum",
    byte_length => "byte_length",
    ceil => "ceil",
    char_length => "char_length",
    collection_id => "collection_id",
    document_id => "document_id",
    exists => "exists",
    exp => "exp",
    floor => "floor",
    is_absent => "is_absent",
    is_error => "is_error",
    length => "length",
    ln => "ln",
    log10 => "log10",
    ltrim => "ltrim",
    map_entries => "map_entries",
    map_keys => "map_keys",
    map_values => "map_values",
    not => "not",
    parent => "parent",
    reverse => "reverse",
    round => "round",
    rtrim => "rtrim",
    sqrt => "sqrt",
    string_reverse => "string_reverse",
    timestamp_to_unix_micros => "timestamp_to_unix_micros",
    timestamp_to_unix_millis => "timestamp_to_unix_millis",
    timestamp_to_unix_seconds => "timestamp_to_unix_seconds",
    to_lower => "to_lower",
    to_upper => "to_upper",
    trim => "trim",
    trunc => "trunc",
    r#type => "type",
    unix_micros_to_timestamp => "unix_micros_to_timestamp",
    unix_millis_to_timestamp => "unix_millis_to_timestamp",
    unix_seconds_to_timestamp => "unix_seconds_to_timestamp",
    vector_length => "vector_length",
}

with_arguments! {
    add => "add",
    array_contains => "array_contains",
    array_contains_all => "array_contains_all",
    array_contains_any => "array_contains_any",
    array_filter => "array_filter",
    array_first_n => "array_first_n",
    array_get => "array_get",
    array_index_of => "array_index_of",
    array_index_of_all => "array_index_of_all",
    array_last_index_of => "array_last_index_of",
    array_last_n => "array_last_n",
    array_maximum_n => "array_maximum_n",
    array_minimum_n => "array_minimum_n",
    array_slice => "array_slice",
    array_transform => "array_transform",
    array_transform_with_index => "array_transform_with_index",
    conditional => "conditional",
    cosine_distance => "cosine_distance",
    divide => "divide",
    dot_product => "dot_product",
    ends_with => "ends_with",
    eq => "equal",
    equal => "equal",
    equal_any => "equal_any",
    euclidean_distance => "euclidean_distance",
    geo_distance => "geo_distance",
    greater_than => "greater_than",
    greater_than_or_equal => "greater_than_or_equal",
    gt => "greater_than",
    gte => "greater_than_or_equal",
    if_absent => "if_absent",
    if_error => "if_error",
    if_null => "if_null",
    is_type => "is_type",
    join => "join",
    less_than => "less_than",
    less_than_or_equal => "less_than_or_equal",
    like => "like",
    log => "log",
    lt => "less_than",
    lte => "less_than_or_equal",
    map_get => "map_get",
    map_remove => "map_remove",
    map_set => "map_set",
    r#mod => "mod",
    multiply => "multiply",
    not_equal => "not_equal",
    not_equal_any => "not_equal_any",
    pow => "pow",
    regex_contains => "regex_contains",
    regex_find => "regex_find",
    regex_find_all => "regex_find_all",
    regex_match => "regex_match",
    split => "split",
    starts_with => "starts_with",
    string_contains => "string_contains",
    string_index_of => "string_index_of",
    string_repeat => "string_repeat",
    string_replace_all => "string_replace_all",
    string_replace_one => "string_replace_one",
    substring => "substring",
    subtract => "subtract",
    timestamp_add => "timestamp_add",
    timestamp_diff => "timestamp_diff",
    timestamp_extract => "timestamp_extract",
    timestamp_subtract => "timestamp_subtract",
    timestamp_truncate => "timestamp_truncate",
}

variadic! {
    and => "and",
    array_concat => "array_concat",
    coalesce => "coalesce",
    concat => "concat",
    logical_maximum => "logical_maximum",
    logical_minimum => "logical_minimum",
    map_merge => "map_merge",
    nor => "nor",
    or => "or",
    string_concat => "string_concat",
    switch_on => "switch_on",
    xor => "xor",
}

aggregates! {
    array_agg => "array_agg",
    array_agg_distinct => "array_agg_distinct",
    average => "average",
    avg => "average",
    count => "count",
    count_distinct => "count_distinct",
    count_if => "count_if",
    first => "first",
    last => "last",
    maximum => "maximum",
    minimum => "minimum",
    sum => "sum",
}
