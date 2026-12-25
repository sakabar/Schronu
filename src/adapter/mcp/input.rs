use super::error::InvalidParams;
use crate::application::daily_capacity::LogicalDateTimePolicyExt;

use crate::application::task_use_case::{
    ApplicationError, BreakdownTaskInput as ApplicationBreakdownTaskInput,
    CompleteTaskInput as ApplicationCompleteTaskInput,
    CreateTaskInput as ApplicationCreateTaskInput, ListTasksFilter, ListTasksPageRequest,
    TaskPeriodField, TaskPeriodFilter, LIST_TASKS_MAX_PAGE_SIZE, MAX_BREAKDOWN_TASK_NAMES,
};
use crate::entity::task::{ProjectCategory, Status};
use chrono::{DateTime, Local, NaiveDate};
use schemars::{generate::SchemaSettings, json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{de::DeserializeOwned, de::IntoDeserializer, Deserialize, Deserializer};
use serde_json::{Map, Value};
use std::borrow::Cow;
use uuid::Uuid;

pub(super) enum ToolInputError {
    Schema(InvalidParams),
    Semantic {
        field: String,
        message: &'static str,
    },
    Application(ApplicationError),
}

const SCHEMA_ERROR_PREFIX: &str = "mcp-schema:";
const SEMANTIC_ERROR_PREFIX: &str = "mcp-semantic:";

pub(super) struct UuidValue(pub(super) Uuid);

impl<'de> Deserialize<'de> for UuidValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Uuid::parse_str(&value).map(Self).map_err(|_| {
            serde::de::Error::custom(format!("{SEMANTIC_ERROR_PREFIX}must be a valid UUID"))
        })
    }
}

impl JsonSchema for UuidValue {
    fn schema_name() -> Cow<'static, str> {
        "UuidValue".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "format": "uuid",
            "description": "A valid UUID string.",
            "examples": ["80d7db87-324e-4e8d-a5b7-ff78cd5bf39a"]
        })
    }
}

pub(super) struct Rfc3339DateTime(pub(super) DateTime<Local>);

impl<'de> Deserialize<'de> for Rfc3339DateTime {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        parse_local_datetime(&value).map(Self).map_err(|_| {
            serde::de::Error::custom(format!(
                "{SEMANTIC_ERROR_PREFIX}must be a valid RFC 3339 date-time"
            ))
        })
    }
}

impl JsonSchema for Rfc3339DateTime {
    fn schema_name() -> Cow<'static, str> {
        "Rfc3339DateTime".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "format": "date-time",
            "description": "An RFC 3339 date-time string with Z or a numeric UTC offset.",
            "examples": ["2026-08-29T10:00:00+09:00", "2026-08-29T01:00:00Z"]
        })
    }
}

pub(super) struct IsoDate(pub(super) NaiveDate);

impl<'de> Deserialize<'de> for IsoDate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let Value::String(value) = value else {
            return Err(serde::de::Error::custom(format!(
                "{SCHEMA_ERROR_PREFIX}must be a YYYY-MM-DD date string"
            )));
        };
        NaiveDate::parse_from_str(&value, "%Y-%m-%d")
            .map(Self)
            .map_err(|_| {
                serde::de::Error::custom(format!(
                    "{SEMANTIC_ERROR_PREFIX}must be a valid calendar date in YYYY-MM-DD format"
                ))
            })
    }
}

impl JsonSchema for IsoDate {
    fn schema_name() -> Cow<'static, str> {
        "IsoDate".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "format": "date",
            "description": "A calendar date in YYYY-MM-DD format without a time or time zone.",
            "examples": ["2026-08-29"]
        })
    }
}

pub(super) struct NonNegativeI64(pub(super) i64);

impl<'de> Deserialize<'de> for NonNegativeI64 {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let Value::Number(value) = value else {
            return Err(serde::de::Error::custom(format!(
                "{SCHEMA_ERROR_PREFIX}must be a non-negative integer"
            )));
        };
        if let Some(value) = value.as_i64() {
            if value >= 0 {
                return Ok(Self(value));
            }
            return Err(serde::de::Error::custom(format!(
                "{SCHEMA_ERROR_PREFIX}must be a non-negative integer"
            )));
        }
        if value.as_u64().is_some() {
            return Err(serde::de::Error::custom(format!(
                "{SEMANTIC_ERROR_PREFIX}is outside the supported integer range"
            )));
        }
        if let Some(value) = value.as_f64() {
            const I64_UPPER_BOUND_EXCLUSIVE: f64 = 9_223_372_036_854_775_808.0;
            if value >= 0.0 && value.fract() == 0.0 {
                if value < I64_UPPER_BOUND_EXCLUSIVE {
                    return Ok(Self(value as i64));
                }
                return Err(serde::de::Error::custom(format!(
                    "{SEMANTIC_ERROR_PREFIX}is outside the supported integer range"
                )));
            }
        }
        Err(serde::de::Error::custom(format!(
            "{SCHEMA_ERROR_PREFIX}must be a non-negative integer"
        )))
    }
}

pub(super) struct PageLimit(pub(super) usize);

impl<'de> Deserialize<'de> for PageLimit {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let Value::Number(value) = value else {
            return Err(serde::de::Error::custom(format!(
                "{SCHEMA_ERROR_PREFIX}must be an integer between 1 and 500"
            )));
        };
        match value.as_u64().and_then(|value| usize::try_from(value).ok()) {
            Some(value) if (1..=LIST_TASKS_MAX_PAGE_SIZE).contains(&value) => Ok(Self(value)),
            _ => Err(serde::de::Error::custom(format!(
                "{SCHEMA_ERROR_PREFIX}must be an integer between 1 and 500"
            ))),
        }
    }
}

impl JsonSchema for PageLimit {
    fn schema_name() -> Cow<'static, str> {
        "PageLimit".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "integer",
            "minimum": 1,
            "maximum": 500,
            "description": "The maximum number of tasks to return, from 1 through 500. Defaults to 100."
        })
    }
}

impl JsonSchema for NonNegativeI64 {
    fn schema_name() -> Cow<'static, str> {
        "NonNegativeI64".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "integer",
            "minimum": 0,
            "description": "A non-negative integer."
        })
    }
}

pub(super) struct NonEmptyString(pub(super) String);

impl<'de> Deserialize<'de> for NonEmptyString {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        if value.is_empty() {
            Err(serde::de::Error::custom(format!(
                "{SCHEMA_ERROR_PREFIX}must not be empty"
            )))
        } else {
            Ok(Self(value))
        }
    }
}

impl JsonSchema for NonEmptyString {
    fn schema_name() -> Cow<'static, str> {
        "NonEmptyString".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "minLength": 1,
            "description": "A non-empty string."
        })
    }
}

pub(super) struct NonEmptyVec<T>(pub(super) Vec<T>);

impl<'de, T> Deserialize<'de> for NonEmptyVec<T>
where
    T: Deserialize<'de>,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let values = Vec::<T>::deserialize(deserializer)?;
        if values.is_empty() {
            Err(serde::de::Error::custom(format!(
                "{SCHEMA_ERROR_PREFIX}must contain at least one item"
            )))
        } else {
            Ok(Self(values))
        }
    }
}

impl<T> JsonSchema for NonEmptyVec<T>
where
    T: JsonSchema,
{
    fn schema_name() -> Cow<'static, str> {
        format!("NonEmptyVec_{}", T::schema_name()).into()
    }

    fn schema_id() -> Cow<'static, str> {
        format!("{}::NonEmptyVec<{}>", module_path!(), T::schema_id()).into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let item_schema = generator.subschema_for::<T>().to_value();
        json_schema!({"type": "array", "items": item_schema, "minItems": 1})
    }
}

#[derive(Default)]
pub(super) enum OptionalValue<T> {
    #[default]
    Missing,
    Value(T),
}

impl<'de, T> Deserialize<'de> for OptionalValue<T>
where
    T: Deserialize<'de>,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        T::deserialize(deserializer).map(Self::Value)
    }
}

impl<T> JsonSchema for OptionalValue<T>
where
    T: JsonSchema,
{
    fn schema_name() -> Cow<'static, str> {
        format!("OptionalValue_{}", T::schema_name()).into()
    }

    fn schema_id() -> Cow<'static, str> {
        format!("{}::OptionalValue<{}>", module_path!(), T::schema_id()).into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        generator.subschema_for::<T>()
    }
}

#[derive(Default)]
pub(super) enum NullablePatch<T> {
    #[default]
    Missing,
    Null,
    Value(T),
}

pub(super) trait NullableValue {
    const WRONG_TYPE_REASON: &'static str;
}

impl NullableValue for Rfc3339DateTime {
    const WRONG_TYPE_REASON: &'static str = "must be a string or null";
}

impl NullableValue for ProjectCategoryValue {
    const WRONG_TYPE_REASON: &'static str = "must be a supported category or null";
}

impl<'de, T> Deserialize<'de> for NullablePatch<T>
where
    T: DeserializeOwned + NullableValue,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        if value.is_null() {
            return Ok(Self::Null);
        }
        serde_json::from_value(value)
            .map(Self::Value)
            .map_err(|error| {
                let message = error.to_string();
                if let Some(reason) = error_reason(&message, SEMANTIC_ERROR_PREFIX) {
                    return serde::de::Error::custom(format!("{SEMANTIC_ERROR_PREFIX}{reason}"));
                }
                if let Some(reason) = error_reason(&message, SCHEMA_ERROR_PREFIX) {
                    return serde::de::Error::custom(format!("{SCHEMA_ERROR_PREFIX}{reason}"));
                }
                serde::de::Error::custom(format!("{SCHEMA_ERROR_PREFIX}{}", T::WRONG_TYPE_REASON))
            })
    }
}

impl<T> JsonSchema for NullablePatch<T>
where
    T: JsonSchema,
{
    fn schema_name() -> Cow<'static, str> {
        format!("NullablePatch_{}", T::schema_name()).into()
    }

    fn schema_id() -> Cow<'static, str> {
        format!("{}::NullablePatch<{}>", module_path!(), T::schema_id()).into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let value_schema = generator.subschema_for::<T>().to_value();
        json_schema!({"anyOf": [value_schema, {"type": "null"}]})
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct GetFocusInput {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct GetTaskInput {
    /// The UUID of the existing task to return.
    pub(super) task_id: UuidValue,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FillLeewayInput {
    /// Inclusive final target logical date (YYYY-MM-DD), today through today + 27.
    pub(super) dist_date: IsoDate,
    /// Omit to preview. Supply the returned plan_id only after approval.
    #[serde(default)]
    pub(super) approved_plan: OptionalValue<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateTaskInput {
    /// The exact task name is preserved without trimming or normalization. Validation trims only to detect blank names and optionally signed ASCII-integer-only names; all Unicode control characters are rejected. Non-control whitespace, Unicode text, quotes, and backslashes are allowed.
    pub(super) name: NonEmptyString,
    /// The estimated work duration as a non-negative integer number of seconds. Omit this field to use the default estimate of 900 seconds.
    #[serde(default)]
    pub(super) estimated_work_seconds: OptionalValue<NonNegativeI64>,
    /// An RFC 3339 date-time with Z or a numeric UTC offset. Providing it sets the original status to Pending, but the effective status can be Todo when the time is not in the future. Omit it for an original status of Todo.
    #[serde(default)]
    pub(super) pending_until: OptionalValue<Rfc3339DateTime>,
}

impl CreateTaskInput {
    pub(super) fn into_application(self) -> ApplicationCreateTaskInput {
        let pending_until = match self.pending_until {
            OptionalValue::Missing => None,
            OptionalValue::Value(pending_until) => Some(pending_until.0),
        };
        let estimated_work_seconds = match self.estimated_work_seconds {
            OptionalValue::Missing => None,
            OptionalValue::Value(seconds) => Some(seconds.0),
        };
        ApplicationCreateTaskInput {
            name: self.name.0,
            pending_until,
            estimated_work_seconds,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct BreakdownTaskInput {
    /// The UUID of the existing task under which the first task is added.
    pub(super) parent_id: UuidValue,
    /// One to 64 task names, each added as a child of the previous task in array order.
    #[schemars(schema_with = "child_task_names_schema")]
    pub(super) names: NonEmptyVec<NonEmptyString>,
    /// A common RFC 3339 date-time with Z or a numeric UTC offset. Providing it sets every created task's original status to Pending, but the effective status can be Todo when the time is not in the future. Inheriting the original parent's deadline can move this time earlier. Omit it for an original status of Todo.
    #[serde(default)]
    pub(super) pending_until: OptionalValue<Rfc3339DateTime>,
}

fn child_task_names_schema(generator: &mut SchemaGenerator) -> Schema {
    let mut schema = generator.subschema_for::<NonEmptyVec<NonEmptyString>>();
    schema.ensure_object().insert(
        "maxItems".to_string(),
        Value::from(MAX_BREAKDOWN_TASK_NAMES),
    );
    let item_schema = schema
        .ensure_object()
        .get_mut("items")
        .and_then(Value::as_object_mut)
        .expect("NonEmptyVec schema must define an object item schema");
    item_schema.insert(
        "description".to_string(),
        Value::from(
            "A task name is preserved exactly without trimming or normalization. Validation trims only to detect blank names and optionally signed ASCII-integer-only names; all Unicode control characters are rejected. Non-control whitespace, Unicode text, quotes, and backslashes are allowed.",
        ),
    );
    schema
}

impl BreakdownTaskInput {
    pub(super) fn into_application(self) -> ApplicationBreakdownTaskInput {
        ApplicationBreakdownTaskInput {
            parent_id: self.parent_id.0,
            names: self.names.0.into_iter().map(|name| name.0).collect(),
            pending_until: match self.pending_until {
                OptionalValue::Missing => None,
                OptionalValue::Value(pending_until) => Some(pending_until.0),
            },
        }
    }
}

const DEFER_TASK_DATE_REQUIRED_REASON: &str =
    "provide exactly one of pending_until or pending_until_date";

pub(super) enum DeferTaskTarget {
    DateTime(DateTime<Local>),
    Date(NaiveDate),
}

#[derive(Deserialize)]
#[serde(try_from = "DeferTaskInputFields")]
pub(super) struct DeferTaskInput {
    task_id: Uuid,
    target: DeferTaskTarget,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = require_defer_task_date)]
struct DeferTaskInputFields {
    /// The UUID of the existing task to defer.
    task_id: UuidValue,
    /// The requested pending-until time as an RFC 3339 date-time with Z or a numeric UTC offset. The existing deadline policy can move it earlier.
    #[serde(default)]
    pending_until: OptionalValue<Rfc3339DateTime>,
    /// The logical date to begin searching for the first available time, in YYYY-MM-DD format. Uses server-local time and searches up to seven logical days, including this date.
    #[serde(default, deserialize_with = "deserialize_defer_date")]
    pending_until_date: OptionalValue<IsoDate>,
}

impl JsonSchema for DeferTaskInput {
    fn schema_name() -> Cow<'static, str> {
        DeferTaskInputFields::schema_name()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        DeferTaskInputFields::json_schema(generator)
    }
}

fn deserialize_defer_date<'de, D>(deserializer: D) -> Result<OptionalValue<IsoDate>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    if let Some(text) = value.as_str() {
        let bytes = text.as_bytes();
        if bytes.len() != 10
            || bytes.iter().enumerate().any(|(index, byte)| match index {
                4 | 7 => *byte != b'-',
                _ => !byte.is_ascii_digit(),
            })
        {
            return Err(serde::de::Error::custom(format!(
                "{SEMANTIC_ERROR_PREFIX}must be a valid calendar date in YYYY-MM-DD format"
            )));
        }
    }
    IsoDate::deserialize(value.into_deserializer())
        .map(OptionalValue::Value)
        .map_err(serde::de::Error::custom)
}

impl DeferTaskInput {
    pub(super) fn into_parts(self) -> (Uuid, DeferTaskTarget) {
        (self.task_id, self.target)
    }
}

impl TryFrom<DeferTaskInputFields> for DeferTaskInput {
    type Error = String;

    fn try_from(fields: DeferTaskInputFields) -> Result<Self, Self::Error> {
        let target = match (fields.pending_until, fields.pending_until_date) {
            (OptionalValue::Value(time), OptionalValue::Missing) => {
                DeferTaskTarget::DateTime(time.0)
            }
            (OptionalValue::Missing, OptionalValue::Value(date)) => DeferTaskTarget::Date(date.0),
            _ => {
                return Err(format!(
                    "{SCHEMA_ERROR_PREFIX}{DEFER_TASK_DATE_REQUIRED_REASON}"
                ))
            }
        };
        Ok(Self {
            task_id: fields.task_id.0,
            target,
        })
    }
}

fn require_defer_task_date(schema: &mut Schema) {
    schema.ensure_object().insert(
        "oneOf".to_string(),
        serde_json::json!([
            {"required": ["pending_until"]},
            {"required": ["pending_until_date"]}
        ]),
    );
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct DeferRoutineTaskInput {
    /// The UUID of the existing routine task to defer. The task must have its own deadline and a parent whose repetition interval is set.
    pub(super) task_id: UuidValue,
}

impl DeferRoutineTaskInput {
    pub(super) fn into_task_id(self) -> Uuid {
        self.task_id.0
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CompleteTaskInput {
    /// The UUID of the existing task to complete. A task with any unfinished direct child cannot be completed.
    pub(super) task_id: UuidValue,
    /// The completion and end time as an RFC 3339 date-time with Z or a numeric UTC offset. Omit it to use the operation time.
    #[serde(default)]
    pub(super) finished_at: OptionalValue<Rfc3339DateTime>,
    /// A non-negative number of seconds to add to the task's existing actual work. Omit it to add 0; the request fails if the resulting total overflows the supported integer range.
    #[serde(default = "zero_non_negative")]
    #[schemars(schema_with = "additional_work_seconds_schema")]
    pub(super) additional_actual_work_seconds: NonNegativeI64,
}

impl CompleteTaskInput {
    pub(super) fn into_application(
        self,
        operation_now: DateTime<Local>,
    ) -> ApplicationCompleteTaskInput {
        ApplicationCompleteTaskInput {
            task_id: self.task_id.0,
            finished_at: match self.finished_at {
                OptionalValue::Missing => operation_now,
                OptionalValue::Value(finished_at) => finished_at.0,
            },
            additional_actual_work_seconds: self.additional_actual_work_seconds.0,
            expected_actual_work_seconds: None,
        }
    }
}

fn zero_non_negative() -> NonNegativeI64 {
    NonNegativeI64(0)
}

fn additional_work_seconds_schema(generator: &mut SchemaGenerator) -> Schema {
    let mut schema = generator.subschema_for::<NonNegativeI64>();
    schema
        .ensure_object()
        .insert("default".to_string(), Value::from(0));
    schema
}

#[derive(Clone, Copy)]
enum UpdateTaskField {
    EstimatedWorkSeconds,
    ActualWorkSeconds,
    DeadlineTime,
    Category,
    DurationStatistics,
    RepetitionDurationUpdatesEnabled,
    Name,
}

impl UpdateTaskField {
    fn name(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::EstimatedWorkSeconds => "estimated_work_seconds",
            Self::ActualWorkSeconds => "actual_work_seconds",
            Self::DeadlineTime => "deadline_time",
            Self::Category => "category",
            Self::DurationStatistics => "duration_statistics",
            Self::RepetitionDurationUpdatesEnabled => "repetition_duration_updates_enabled",
        }
    }

    fn is_provided(self, fields: &UpdateTaskInputFields) -> bool {
        match self {
            Self::Name => !matches!(fields.name, OptionalValue::Missing),
            Self::EstimatedWorkSeconds => {
                !matches!(fields.estimated_work_seconds, OptionalValue::Missing)
            }
            Self::ActualWorkSeconds => {
                !matches!(fields.actual_work_seconds, OptionalValue::Missing)
            }
            Self::DeadlineTime => !matches!(fields.deadline_time, NullablePatch::Missing),
            Self::Category => !matches!(fields.category, NullablePatch::Missing),
            Self::DurationStatistics => {
                !matches!(fields.duration_statistics, OptionalValue::Missing)
            }
            Self::RepetitionDurationUpdatesEnabled => !matches!(
                fields.repetition_duration_updates_enabled,
                OptionalValue::Missing
            ),
        }
    }
}

const UPDATE_TASK_FIELDS: [UpdateTaskField; 7] = [
    UpdateTaskField::EstimatedWorkSeconds,
    UpdateTaskField::ActualWorkSeconds,
    UpdateTaskField::DeadlineTime,
    UpdateTaskField::Category,
    UpdateTaskField::DurationStatistics,
    UpdateTaskField::RepetitionDurationUpdatesEnabled,
    UpdateTaskField::Name,
];
const UPDATE_TASK_FIELD_REQUIRED_REASON: &str = "must include at least one field to update";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct DurationStatisticsInput {
    pub(super) sample_size: u64,
    pub(super) mean_duration_seconds: f64,
    pub(super) m2_duration_seconds_squared: f64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(try_from = "UpdateTaskInputFields")]
pub(super) struct UpdateTaskInput {
    pub(super) task_id: UuidValue,
    pub(super) name: OptionalValue<NonEmptyString>,
    pub(super) estimated_work_seconds: OptionalValue<NonNegativeI64>,
    pub(super) actual_work_seconds: OptionalValue<NonNegativeI64>,
    pub(super) deadline_time: NullablePatch<Rfc3339DateTime>,
    pub(super) category: NullablePatch<ProjectCategoryValue>,
    pub(super) duration_statistics: OptionalValue<DurationStatisticsInput>,
    pub(super) repetition_duration_updates_enabled: OptionalValue<bool>,
}

pub(super) struct UpdateTaskChanges {
    pub(super) task_id: Uuid,
    pub(super) name: Option<String>,
    pub(super) estimated_work_seconds: Option<i64>,
    pub(super) actual_work_seconds: Option<i64>,
    pub(super) deadline_time: Option<Option<DateTime<Local>>>,
    pub(super) category: Option<Option<ProjectCategory>>,
    pub(super) duration_statistics: Option<DurationStatisticsInput>,
    pub(super) repetition_duration_updates_enabled: Option<bool>,
}

impl UpdateTaskInput {
    pub(super) fn into_changes(self) -> UpdateTaskChanges {
        let estimated_work_seconds = match self.estimated_work_seconds {
            OptionalValue::Missing => None,
            OptionalValue::Value(seconds) => Some(seconds.0),
        };
        let actual_work_seconds = match self.actual_work_seconds {
            OptionalValue::Missing => None,
            OptionalValue::Value(seconds) => Some(seconds.0),
        };
        let deadline_time = match self.deadline_time {
            NullablePatch::Missing => None,
            NullablePatch::Null => Some(None),
            NullablePatch::Value(deadline_time) => Some(Some(deadline_time.0)),
        };
        let category = match self.category {
            NullablePatch::Missing => None,
            NullablePatch::Null => Some(None),
            NullablePatch::Value(category) => Some(Some(category.into_category())),
        };

        UpdateTaskChanges {
            task_id: self.task_id.0,
            name: match self.name {
                OptionalValue::Missing => None,
                OptionalValue::Value(name) => Some(name.0),
            },
            estimated_work_seconds,
            actual_work_seconds,
            deadline_time,
            category,
            duration_statistics: match self.duration_statistics {
                OptionalValue::Missing => None,
                OptionalValue::Value(statistics) => Some(statistics),
            },
            repetition_duration_updates_enabled: match self.repetition_duration_updates_enabled {
                OptionalValue::Missing => None,
                OptionalValue::Value(enabled) => Some(enabled),
            },
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = require_update_task_field)]
struct UpdateTaskInputFields {
    /// The UUID of the existing task to update.
    task_id: UuidValue,
    /// Set the task's name without trimming or normalization. Blank names, optionally signed ASCII-integer-only names, and Unicode control characters are rejected.
    #[serde(default)]
    name: OptionalValue<NonEmptyString>,
    /// Set the estimated work duration to a non-negative integer number of seconds. Omit this field to leave the estimate unchanged.
    #[serde(default)]
    estimated_work_seconds: OptionalValue<NonNegativeI64>,
    /// Set the task's actual work duration to a non-negative integer number of seconds. Omit this field to leave the actual work unchanged.
    #[serde(default)]
    actual_work_seconds: OptionalValue<NonNegativeI64>,
    /// For a non-null RFC 3339 date-time with Z or a numeric UTC offset, apply it as a deadline upper bound to the unfinished target and its unfinished descendants; existing earlier deadlines are preserved. If the selected target is completed, neither it nor any descendants are changed. Pass null to clear only the selected task's deadline. Omit this field to leave the deadline unchanged.
    #[serde(default)]
    deadline_time: NullablePatch<Rfc3339DateTime>,
    /// Set the root project's category to one of the supported values, or pass null to clear it. Omit this field to leave the category unchanged.
    #[serde(default)]
    category: NullablePatch<ProjectCategoryValue>,
    /// Replace all three duration statistics on a task with repetition_interval_days. Set all values to zero to reset the statistics.
    #[serde(default)]
    duration_statistics: OptionalValue<DurationStatisticsInput>,
    /// Enable or disable automatic duration statistics and estimate adjustment on a task with repetition_interval_days. Omit this field to keep the current setting.
    #[serde(default)]
    repetition_duration_updates_enabled: OptionalValue<bool>,
}

impl TryFrom<UpdateTaskInputFields> for UpdateTaskInput {
    type Error = String;

    fn try_from(fields: UpdateTaskInputFields) -> Result<Self, Self::Error> {
        if !UPDATE_TASK_FIELDS
            .iter()
            .any(|field| field.is_provided(&fields))
        {
            return Err(format!(
                "{SCHEMA_ERROR_PREFIX}{UPDATE_TASK_FIELD_REQUIRED_REASON}"
            ));
        }

        Ok(Self {
            task_id: fields.task_id,
            name: fields.name,
            estimated_work_seconds: fields.estimated_work_seconds,
            actual_work_seconds: fields.actual_work_seconds,
            deadline_time: fields.deadline_time,
            category: fields.category,
            duration_statistics: fields.duration_statistics,
            repetition_duration_updates_enabled: fields.repetition_duration_updates_enabled,
        })
    }
}

fn require_update_task_field(schema: &mut Schema) {
    let alternatives = UPDATE_TASK_FIELDS
        .iter()
        .map(|field| serde_json::json!({"required": [field.name()]}))
        .collect();
    schema
        .ensure_object()
        .insert("anyOf".to_string(), Value::Array(alternatives));
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ListTasksInput {
    /// A half-open RFC 3339 date-time range [from, until) applied to the selected task field. This filter is combined with status and category filters using AND. Omit this field to skip period filtering.
    #[serde(default)]
    pub(super) period: OptionalValue<TaskPeriodInput>,
    /// Effective task statuses to include. Values within the array are combined using OR. Omit this field or pass an empty array to skip status filtering.
    #[serde(default)]
    pub(super) statuses: OptionalValue<Vec<StatusValue>>,
    /// Categories to include. Values within the array are combined using OR, and null selects uncategorized tasks. Omit this field or pass an empty array to skip category filtering.
    #[serde(default)]
    #[schemars(schema_with = "categories_schema")]
    pub(super) categories: OptionalValue<Vec<Option<ProjectCategoryValue>>>,
    /// A Unicode-lowercased substring matched against task names without Unicode normalization. An empty string behaves as no query filter.
    #[serde(default)]
    pub(super) query: OptionalValue<String>,
    /// Restrict traversal to this task and its descendants. The request fails with task_not_found when the UUID does not exist.
    #[serde(default)]
    pub(super) root_task_id: OptionalValue<UuidValue>,
    /// Return at most this many matching tasks, from 1 through 500. Defaults to 100. May be changed between pages.
    #[serde(default)]
    pub(super) limit: OptionalValue<PageLimit>,
    /// Continue from an opaque next_cursor returned by a prior list_tasks call with the same filters. Only limit may change.
    #[serde(default)]
    pub(super) cursor: OptionalValue<String>,
    /// Return all matching tasks without pagination. Cannot be combined with limit or cursor.
    #[serde(default)]
    pub(super) unbounded: OptionalValue<bool>,
}

impl ListTasksInput {
    pub(super) fn into_page_request(self) -> Result<ListTasksPageRequest, ApplicationError> {
        let unbounded = matches!(self.unbounded, OptionalValue::Value(true));
        if unbounded
            && (!matches!(self.limit, OptionalValue::Missing)
                || !matches!(self.cursor, OptionalValue::Missing))
        {
            return Err(ApplicationError::InvalidInput {
                field: "unbounded",
                reason: "cannot be combined with limit or cursor",
            });
        }

        let filter = ListTasksFilter {
            period: match self.period {
                OptionalValue::Missing => None,
                OptionalValue::Value(period) => Some(period.into_filter()),
            },
            statuses: match self.statuses {
                OptionalValue::Missing => Vec::new(),
                OptionalValue::Value(statuses) => {
                    statuses.into_iter().map(StatusValue::into_status).collect()
                }
            },
            categories: match self.categories {
                OptionalValue::Missing => Vec::new(),
                OptionalValue::Value(categories) => categories
                    .into_iter()
                    .map(|category| category.map(ProjectCategoryValue::into_category))
                    .collect(),
            },
        };
        Ok(ListTasksPageRequest {
            filter,
            query: match self.query {
                OptionalValue::Missing => None,
                OptionalValue::Value(query) => Some(query),
            },
            root_task_id: match self.root_task_id {
                OptionalValue::Missing => None,
                OptionalValue::Value(root_task_id) => Some(root_task_id.0),
            },
            limit: if unbounded {
                None
            } else {
                Some(match self.limit {
                    OptionalValue::Missing => 100,
                    OptionalValue::Value(limit) => limit.0,
                })
            },
            cursor: match self.cursor {
                OptionalValue::Missing => None,
                OptionalValue::Value(cursor) => Some(cursor),
            },
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct TaskPeriodInput {
    /// The task date-time field to filter. scheduled_start selects tasks with at least one calculated schedule segment whose start is within the range; created_at, deadline, and completed_at select their corresponding timestamps.
    pub(super) field: TaskPeriodFieldValue,
    /// The inclusive start of the period as an RFC 3339 date-time string with Z or a numeric UTC offset. Must be earlier than until.
    pub(super) from: Rfc3339DateTime,
    /// The exclusive end of the period as an RFC 3339 date-time string with Z or a numeric UTC offset. Must be later than from.
    pub(super) until: Rfc3339DateTime,
}

impl TaskPeriodInput {
    fn into_filter(self) -> TaskPeriodFilter {
        TaskPeriodFilter {
            field: self.field.into_field(),
            from: self.from.0,
            until: self.until.0,
        }
    }
}

pub(super) enum TaskPeriodFieldValue {
    ScheduledStart,
    CreatedAt,
    Deadline,
    CompletedAt,
}

impl TaskPeriodFieldValue {
    fn into_field(self) -> TaskPeriodField {
        match self {
            Self::ScheduledStart => TaskPeriodField::ScheduledStart,
            Self::CreatedAt => TaskPeriodField::CreatedAt,
            Self::Deadline => TaskPeriodField::Deadline,
            Self::CompletedAt => TaskPeriodField::CompletedAt,
        }
    }
}

impl<'de> Deserialize<'de> for TaskPeriodFieldValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        match value.as_str() {
            "scheduled_start" => Ok(Self::ScheduledStart),
            "created_at" => Ok(Self::CreatedAt),
            "deadline" => Ok(Self::Deadline),
            "completed_at" => Ok(Self::CompletedAt),
            _ => Err(serde::de::Error::custom(format!(
                "{SCHEMA_ERROR_PREFIX}must be a supported period field"
            ))),
        }
    }
}

impl JsonSchema for TaskPeriodFieldValue {
    fn schema_name() -> Cow<'static, str> {
        "TaskPeriodFieldValue".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "enum": ["scheduled_start", "created_at", "deadline", "completed_at"]
        })
    }
}

pub(super) enum StatusValue {
    Todo,
    Pending,
    Done,
}

impl StatusValue {
    fn into_status(self) -> Status {
        match self {
            Self::Todo => Status::Todo,
            Self::Pending => Status::Pending,
            Self::Done => Status::Done,
        }
    }
}

impl<'de> Deserialize<'de> for StatusValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match Value::deserialize(deserializer)? {
            Value::String(value) => match value.as_str() {
                "todo" => Ok(Self::Todo),
                "pending" => Ok(Self::Pending),
                "done" => Ok(Self::Done),
                _ => Err(serde::de::Error::custom(format!(
                    "{SCHEMA_ERROR_PREFIX}must be todo, pending, or done"
                ))),
            },
            _ => Err(serde::de::Error::custom(format!(
                "{SCHEMA_ERROR_PREFIX}must be todo, pending, or done"
            ))),
        }
    }
}

impl JsonSchema for StatusValue {
    fn schema_name() -> Cow<'static, str> {
        "StatusValue".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "enum": ["todo", "pending", "done"]})
    }
}

pub(super) enum ProjectCategoryValue {
    Earning,
    Sustaining,
    Recovery,
    Investment,
    Consumption,
}

impl ProjectCategoryValue {
    fn into_category(self) -> ProjectCategory {
        match self {
            Self::Earning => ProjectCategory::Earning,
            Self::Sustaining => ProjectCategory::Sustaining,
            Self::Recovery => ProjectCategory::Recovery,
            Self::Investment => ProjectCategory::Investment,
            Self::Consumption => ProjectCategory::Consumption,
        }
    }
}

impl JsonSchema for ProjectCategoryValue {
    fn schema_name() -> Cow<'static, str> {
        "ProjectCategoryValue".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "enum": ["earning", "sustaining", "recovery", "investment", "consumption"]
        })
    }
}

impl<'de> Deserialize<'de> for ProjectCategoryValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match Value::deserialize(deserializer)? {
            Value::String(value) => match value.as_str() {
                "earning" => Ok(Self::Earning),
                "sustaining" => Ok(Self::Sustaining),
                "recovery" => Ok(Self::Recovery),
                "investment" => Ok(Self::Investment),
                "consumption" => Ok(Self::Consumption),
                _ => Err(serde::de::Error::custom(format!(
                    "{SCHEMA_ERROR_PREFIX}must be a supported category or null"
                ))),
            },
            _ => Err(serde::de::Error::custom(format!(
                "{SCHEMA_ERROR_PREFIX}must be a supported category or null"
            ))),
        }
    }
}

fn categories_schema(generator: &mut SchemaGenerator) -> Schema {
    let category_schema = generator.subschema_for::<ProjectCategoryValue>().to_value();
    json_schema!({
        "type": "array",
        "items": {"anyOf": [category_schema, {"type": "null"}]}
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct GetScheduleInput {
    /// The logical date at the inclusive start of the range, in YYYY-MM-DD format without a time or time zone. Its boundary is the configured start_of_day_time in server-local time (06:00 by default). With no until, selects this one logical day; with no from or until, the range starts now.
    #[serde(default)]
    pub(super) from: OptionalValue<IsoDate>,
    /// The logical date at the exclusive end of the range, in YYYY-MM-DD format without a time or time zone. Its boundary is the configured start_of_day_time in server-local time (06:00 by default). With no from, the range starts now; with neither bound, it ends at the next configured day-start boundary.
    #[serde(default)]
    pub(super) until: OptionalValue<IsoDate>,
}

impl GetScheduleInput {
    #[cfg(test)]
    pub(super) fn into_period(
        self,
        now: DateTime<Local>,
    ) -> Result<(DateTime<Local>, DateTime<Local>), ToolInputError> {
        self.into_period_with_policy(
            now,
            crate::entity::datetime::LogicalDateTimePolicy::new(
                crate::entity::datetime::DEFAULT_END_OF_DAY_OFFSET_MINUTES,
            ),
        )
    }
    pub(super) fn into_period_with_policy(
        self,
        now: DateTime<Local>,
        policy: crate::entity::datetime::LogicalDateTimePolicy,
    ) -> Result<(DateTime<Local>, DateTime<Local>), ToolInputError> {
        let from = match self.from {
            OptionalValue::Missing => None,
            OptionalValue::Value(date) => Some(schedule_day_start(policy, date, "from")?),
        };
        let until = match self.until {
            OptionalValue::Missing => None,
            OptionalValue::Value(date) => Some(schedule_day_start(policy, date, "until")?),
        };

        let (from, until) = match (from, until) {
            (Some(from), Some(until)) => (from, until),
            (Some(from), None) => (
                from,
                policy
                    .try_next_logical_date_start(from)
                    .map_err(ToolInputError::Application)?,
            ),
            (None, Some(until)) => (now, until),
            (None, None) => (
                now,
                policy
                    .try_next_logical_date_start(now)
                    .map_err(ToolInputError::Application)?,
            ),
        };
        if from >= until {
            return Err(ToolInputError::Semantic {
                field: "until".to_string(),
                message: "must be later than from",
            });
        }

        Ok((from, until))
    }
}

fn schedule_day_start(
    policy: crate::entity::datetime::LogicalDateTimePolicy,
    date: IsoDate,
    _field: &'static str,
) -> Result<DateTime<Local>, ToolInputError> {
    policy
        .try_logical_date_start(date.0)
        .map_err(ToolInputError::Application)
}

pub(super) fn generated_input_schema<T: JsonSchema>() -> Value {
    let mut settings = SchemaSettings::draft07();
    settings.meta_schema = None;
    settings.inline_subschemas = true;
    let mut schema = settings.into_generator().root_schema_for::<T>().to_value();
    if let Some(object) = schema.as_object_mut() {
        object.remove("title");
        if object.get("type") == Some(&Value::String("object".to_string())) {
            object
                .entry("properties")
                .or_insert_with(|| Value::Object(Map::new()));
            object
                .entry("required")
                .or_insert_with(|| Value::Array(Vec::new()));
        }
    }
    schema
}

pub(super) fn decode_input<T: DeserializeOwned + JsonSchema>(
    value: &Value,
) -> Result<T, ToolInputError> {
    preflight_object_contract::<T>(value)?;
    let deserializer = value.clone().into_deserializer();
    serde_path_to_error::deserialize(deserializer).map_err(classify_decode_error)
}

fn preflight_object_contract<T: JsonSchema>(value: &Value) -> Result<(), ToolInputError> {
    let arguments = value.as_object().ok_or_else(|| {
        ToolInputError::Schema(InvalidParams {
            field: "arguments".to_string(),
            reason: "must be an object",
        })
    })?;
    let schema = generated_input_schema::<T>();
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .expect("generated MCP input schema must define object properties");

    if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
        if let Some(field) = arguments
            .keys()
            .find(|field| !properties.contains_key(field.as_str()))
        {
            return Err(ToolInputError::Schema(InvalidParams {
                field: format!("arguments.{field}"),
                reason: "additional property is not allowed",
            }));
        }
    }

    let required = schema
        .get("required")
        .and_then(Value::as_array)
        .expect("generated MCP input schema must define required fields");
    if let Some(field) = required
        .iter()
        .filter_map(Value::as_str)
        .find(|field| !arguments.contains_key(*field))
    {
        return Err(ToolInputError::Schema(InvalidParams {
            field: field.to_string(),
            reason: "field is required",
        }));
    }

    for (field, property_schema) in properties {
        let Some(max_items) = property_schema.get("maxItems").and_then(Value::as_u64) else {
            continue;
        };
        let Some(items) = arguments.get(field).and_then(Value::as_array) else {
            continue;
        };
        if u64::try_from(items.len()).unwrap_or(u64::MAX) > max_items {
            return Err(ToolInputError::Schema(InvalidParams {
                field: field.clone(),
                reason: "array has too many items",
            }));
        }
    }

    if required_alternatives_are_unmet(&schema, arguments) {
        return Err(ToolInputError::Schema(InvalidParams {
            field: "arguments".to_string(),
            reason: UPDATE_TASK_FIELD_REQUIRED_REASON,
        }));
    }

    Ok(())
}

fn required_alternatives_are_unmet(schema: &Value, arguments: &Map<String, Value>) -> bool {
    let Some(alternatives) = schema.get("anyOf").and_then(Value::as_array) else {
        return false;
    };
    let mut has_required_alternative = false;

    for alternative in alternatives {
        let Some(required) = alternative.get("required").and_then(Value::as_array) else {
            return false;
        };
        has_required_alternative = true;
        if required.iter().all(|field| {
            field
                .as_str()
                .is_some_and(|field| arguments.contains_key(field))
        }) {
            return false;
        }
    }

    has_required_alternative
}

fn classify_decode_error(error: serde_path_to_error::Error<serde_json::Error>) -> ToolInputError {
    let path = error.path().to_string();
    let message = error.inner().to_string();
    if let Some(reason) = error_reason(&message, SEMANTIC_ERROR_PREFIX) {
        return ToolInputError::Semantic {
            field: path,
            message: semantic_reason(reason),
        };
    }
    if let Some(reason) = error_reason(&message, SCHEMA_ERROR_PREFIX) {
        let field = if matches!(
            reason,
            UPDATE_TASK_FIELD_REQUIRED_REASON | DEFER_TASK_DATE_REQUIRED_REASON
        ) && (path.is_empty() || path == ".")
        {
            "arguments".to_string()
        } else {
            path
        };
        return ToolInputError::Schema(InvalidParams {
            field,
            reason: schema_reason(reason),
        });
    }
    structural_decode_error(path, &message)
}

fn error_reason<'a>(message: &'a str, prefix: &str) -> Option<&'a str> {
    let message = message.strip_prefix(prefix)?;
    Some(message.split(" at line ").next().unwrap_or_default())
}

fn semantic_reason(reason: &str) -> &'static str {
    match reason {
        "must be a valid UUID" => "must be a valid UUID",
        "must be a valid RFC 3339 date-time" => "must be a valid RFC 3339 date-time",
        "must be a valid calendar date in YYYY-MM-DD format" => {
            "must be a valid calendar date in YYYY-MM-DD format"
        }
        "is outside the supported integer range" => "is outside the supported integer range",
        _ => "contains an invalid value",
    }
}

fn schema_reason(reason: &str) -> &'static str {
    match reason {
        "must be a non-negative integer" => "must be a non-negative integer",
        "must not be empty" => "must not be empty",
        "must contain at least one item" => "must contain at least one item",
        "must be a string or null" => "must be a string or null",
        "must be a YYYY-MM-DD date string" => "must be a YYYY-MM-DD date string",
        "must be a supported period field" => "must be a supported period field",
        "must be todo, pending, or done" => "must be todo, pending, or done",
        "must be a supported category or null" => "must be a supported category or null",
        UPDATE_TASK_FIELD_REQUIRED_REASON => UPDATE_TASK_FIELD_REQUIRED_REASON,
        DEFER_TASK_DATE_REQUIRED_REASON => DEFER_TASK_DATE_REQUIRED_REASON,
        _ => "has an invalid value",
    }
}

fn structural_decode_error(path: String, message: &str) -> ToolInputError {
    if let Some(field) = quoted_serde_field(message, "unknown field `") {
        return ToolInputError::Schema(InvalidParams {
            field: child_field_path(&path, &field, true),
            reason: "additional property is not allowed",
        });
    }
    if let Some(field) = quoted_serde_field(message, "missing field `") {
        return ToolInputError::Schema(InvalidParams {
            field: child_field_path(&path, &field, false),
            reason: "field is required",
        });
    }
    if (path.is_empty() || path == ".")
        && (message.contains("expected struct") || message.contains("expected a map"))
    {
        return ToolInputError::Schema(InvalidParams {
            field: "arguments".to_string(),
            reason: "must be an object",
        });
    }
    let reason = if message.contains("expected struct") || message.contains("expected a map") {
        "must be an object"
    } else if message.contains("expected a sequence") {
        "must be an array"
    } else if message.contains("expected a string") {
        "must be a string"
    } else if message.contains("expected an integer") {
        "must be a non-negative integer"
    } else {
        "has an invalid type"
    };
    ToolInputError::Schema(InvalidParams {
        field: path,
        reason,
    })
}

fn child_field_path(parent: &str, field: &str, root_has_arguments_prefix: bool) -> String {
    if parent.is_empty() || parent == "." {
        return if root_has_arguments_prefix {
            format!("arguments.{field}")
        } else {
            field.to_string()
        };
    }
    if root_has_arguments_prefix && parent == field {
        return format!("arguments.{field}");
    }
    if root_has_arguments_prefix && parent.ends_with(&format!(".{field}")) {
        return parent.to_string();
    }
    format!("{parent}.{field}")
}

fn quoted_serde_field(message: &str, prefix: &str) -> Option<String> {
    let start = message.find(prefix)? + prefix.len();
    Some(message[start..].split('`').next()?.to_string())
}

fn parse_local_datetime(value: &str) -> Result<DateTime<Local>, chrono::ParseError> {
    DateTime::parse_from_rfc3339(value).map(|time| time.with_timezone(&Local))
}

#[cfg(test)]
#[allow(dead_code)]
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CommonInputContractFields {
    task_id: UuidValue,
    #[serde(default)]
    deadline_time: NullablePatch<Rfc3339DateTime>,
    pending_until: Rfc3339DateTime,
    date: IsoDate,
    work_seconds: NonNegativeI64,
    name: NonEmptyString,
}

#[cfg(test)]
struct CommonInputContract {
    schema: Value,
}

#[cfg(test)]
impl CommonInputContract {
    fn schema(&self) -> &Value {
        &self.schema
    }

    fn decode(&self, value: &Value) -> Result<(), ToolInputError> {
        decode_input::<CommonInputContractFields>(value).map(|_| ())
    }
}

#[cfg(test)]
fn common_input_contract() -> CommonInputContract {
    CommonInputContract {
        schema: generated_input_schema::<CommonInputContractFields>(),
    }
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod tests;
