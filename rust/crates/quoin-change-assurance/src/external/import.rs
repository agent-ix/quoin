// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Forming a baseline from the rows of one export.
//!
//! The caller reads the file into an [`ExportTable`]. Everything here is a
//! function of that table, the mapping and the [`Capture`].

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use quoin_store::JsonValue;
use unicode_normalization::UnicodeNormalization as _;

use super::baseline::{BaselineManifest, ConfigurationItem};
use super::setting::{SettingContent, SettingState, SystemSetting, optional_text};
use super::source::{BaselineSource, Moment, SourceCompleteness, system_name};
use super::{malformed, qualified_id};
use crate::error::{ChangeAssuranceError, Subject};
use crate::ids::Revision;
use crate::model::attestation::is_sha256_digest;
use crate::model::json::{Fields, number};

const MAPPING: Subject = Subject::ExternalMapping;
const EXPORT: Subject = Subject::ExternalExport;

/// What joins the texts of several `setting` columns.
const SETTING_SEPARATOR: &str = " / ";

/// How an export file is written.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExportFormat {
    /// Delimited text with one header row.
    Csv {
        /// The character between two fields.
        delimiter: char,
    },
    /// A list of JSON objects.
    Json {
        /// The member names that lead from the document to the list.
        rows: Vec<String>,
    },
}

/// A name as a reader sees it: without capitals, signs that nobody sees and more
/// than one space, and with each letter in one coding.
fn folded(name: &str) -> String {
    let is_hidden = |sign: &char| {
        matches!(
            sign,
            '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}'
        )
    };
    let seen: String = name.nfkc().filter(|sign| !is_hidden(sign)).collect();
    let words: Vec<&str> = seen.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// One cell of an export row. A cell that the row does not have is not listed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Cell {
    /// Text, empty text included.
    Text(String),
    /// The JSON text of a value that is not a string.
    Json(String),
}

impl Cell {
    /// The text of the cell, or `None` when the cell is empty or null.
    fn filled(&self) -> Option<&str> {
        match self {
            Self::Text(text) => (!text.is_empty()).then_some(text),
            Self::Json(text) => (text != "null").then_some(text),
        }
    }
}

/// One row of an export.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportRow {
    /// The position of the row, from 1. A CSV header is not counted.
    pub number: u64,
    /// The cells by column name.
    pub cells: BTreeMap<String, Cell>,
}

/// The rows of an export.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExportTable {
    /// Every column as the export names it. A repeated CSV column is repeated.
    pub columns: Vec<String>,
    /// The rows in the order of the export.
    pub rows: Vec<ExportRow>,
    /// The last row of a CSV export has no line end, as in a file that was cut.
    pub open_end: bool,
}

/// The refusal of row `number` of an export.
#[must_use]
pub fn refused_row(number: u64, cause: &str) -> ChangeAssuranceError {
    malformed(EXPORT, &format!("row {number}: {cause}"))
}

/// The refusal of an export as a whole.
#[must_use]
pub fn refused_export(cause: &str) -> ChangeAssuranceError {
    malformed(EXPORT, cause)
}

/// When and how an export was taken.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Capture {
    /// The revision of the manifest to form.
    pub revision: Revision,
    /// When the export was taken.
    pub captured_at: Moment,
    /// The first instant at which the export no longer counts as fresh.
    pub fresh_until: Option<Moment>,
    /// What the person states about the export. Without a statement, or without
    /// `fresh_until`, the source is partial.
    pub completeness: Option<SourceCompleteness>,
    /// The digest of the exact export file.
    pub export_digest: String,
}

/// Which export columns become which members, and whose settings they are.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportMapping {
    format: ExportFormat,
    baseline_id: String,
    coverage_scope_id: String,
    system: String,
    environment: String,
    columns: Columns,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Columns {
    setting: Vec<String>,
    value: Option<String>,
    export_digest: Option<String>,
    version: Option<String>,
    changed_by: Option<String>,
    approved_by: Option<String>,
    changed_at: Option<String>,
}

impl Columns {
    fn read(fields: Fields<'_>) -> Result<Self, ChangeAssuranceError> {
        let mut allowed = vec!["setting"];
        allowed.extend(
            [
                "value",
                "export_digest",
                "version",
                "changed_by",
                "approved_by",
                "changed_at",
            ]
            .into_iter()
            .filter(|name| fields.optional(name).is_some()),
        );
        fields.exact(&allowed)?;
        let columns = Self {
            setting: fields.string_array("setting", true, true)?,
            value: optional_text(fields, "value")?,
            export_digest: optional_text(fields, "export_digest")?,
            version: optional_text(fields, "version")?,
            changed_by: optional_text(fields, "changed_by")?,
            approved_by: optional_text(fields, "approved_by")?,
            changed_at: optional_text(fields, "changed_at")?,
        };
        if columns.value.is_none() && columns.export_digest.is_none() {
            return Err(malformed(
                MAPPING,
                "columns needs value, export_digest or both",
            ));
        }
        Ok(columns)
    }

    fn names(&self) -> impl Iterator<Item = &String> {
        self.setting.iter().chain(
            [
                &self.value,
                &self.export_digest,
                &self.version,
                &self.changed_by,
                &self.approved_by,
                &self.changed_at,
            ]
            .into_iter()
            .flatten(),
        )
    }
}

impl ImportMapping {
    /// Read a mapping document.
    ///
    /// # Errors
    ///
    /// Refuses an unknown or missing member and a malformed one.
    #[implements("FR-294-AC-12")]
    pub fn from_json(value: &JsonValue) -> Result<Self, ChangeAssuranceError> {
        let fields = Fields::read(value, MAPPING, "mapping")?;
        let mut allowed = vec![
            "schema_version",
            "format",
            "baseline_id",
            "coverage_scope_id",
            "system",
            "environment",
            "columns",
        ];
        let format = match fields.text("format")? {
            "csv" => {
                let delimiter = match fields.optional("delimiter") {
                    None => ',',
                    Some(name) => {
                        allowed.push("delimiter");
                        match name.as_str() {
                            Some("comma") => ',',
                            Some("semicolon") => ';',
                            Some("tab") => '\t',
                            _ => return Err(malformed(MAPPING, "delimiter")),
                        }
                    }
                };
                ExportFormat::Csv { delimiter }
            }
            "json" => {
                let rows = if fields.optional("rows").is_some() {
                    allowed.push("rows");
                    fields.string_array("rows", true, false)?
                } else {
                    Vec::new()
                };
                ExportFormat::Json { rows }
            }
            _ => return Err(malformed(MAPPING, "format")),
        };
        fields.exact(&allowed)?;
        fields.equals("schema_version", &number(1)?)?;
        Ok(Self {
            format,
            baseline_id: qualified_id(fields, "baseline_id")?,
            coverage_scope_id: qualified_id(fields, "coverage_scope_id")?,
            system: system_name(fields)?,
            environment: fields.non_empty("environment")?.as_str().to_owned(),
            columns: Columns::read(fields.nested("columns")?)?,
        })
    }

    /// How the export file is written.
    #[must_use]
    pub const fn format(&self) -> &ExportFormat {
        &self.format
    }

    /// The columns of `table` that no member of the baseline is read from.
    #[must_use]
    #[implements("FR-294-AC-8")]
    pub fn unread_columns(&self, table: &ExportTable) -> Vec<String> {
        table
            .columns
            .iter()
            .filter(|column| !self.columns.names().any(|name| name == *column))
            .cloned()
            .collect()
    }

    /// What was read and may not be what the outside system holds. None of it is
    /// refused, because an export can be so on purpose.
    #[must_use]
    #[implements("FR-294-AC-13", "FR-294-AC-14")]
    pub fn doubts(&self, table: &ExportTable) -> Vec<String> {
        let mut doubts = Vec::new();
        if table.open_end {
            doubts.push("the last row has no line end, so the file may be cut".to_owned());
        }
        let mut blank = Vec::new();
        let mut empty = Vec::new();
        let mut alike = Vec::new();
        let mut first_rows = BTreeMap::new();
        for row in &table.rows {
            let parts = self.columns.parts(row);
            for (column, part) in self.columns.setting.iter().zip(&parts) {
                if part.trim().is_empty() {
                    blank.push(format!("row {} has no {column:?}", row.number));
                }
            }
            if self.columns.has_empty_value(row) {
                empty.push(format!("the value of row {} is empty", row.number));
            }
            let folded: Vec<String> = parts.iter().map(|part| folded(part)).collect();
            let first = *first_rows.entry(folded).or_insert(row.number);
            if first != row.number {
                alike.push(format!(
                    "the settings of rows {first} and {} differ only in capitals, spaces, hidden \
                     signs or how a letter is coded",
                    row.number
                ));
            }
        }
        for found in [blank, empty, alike] {
            let more = found.len().saturating_sub(1);
            doubts.extend(found.into_iter().next().map(|first| match more {
                0 => first,
                _ => format!("{first}, and {more} more such cases"),
            }));
        }
        doubts
    }

    /// Form the baseline of `table`.
    ///
    /// # Errors
    ///
    /// Refuses an export without rows, a mapped column that is absent or
    /// repeated, contradictory times, and the first row that is not a setting.
    #[implements("FR-294-AC-3", "FR-294-AC-7", "FR-294-AC-8")]
    pub fn baseline(
        &self,
        table: &ExportTable,
        capture: Capture,
    ) -> Result<BaselineManifest, ChangeAssuranceError> {
        if table.rows.is_empty() {
            return Err(refused_export("the export has no rows"));
        }
        for name in self.columns.names() {
            match table
                .columns
                .iter()
                .filter(|column| *column == name)
                .count()
            {
                0 => return Err(refused_export(&format!("no column {name:?}"))),
                1 => {}
                _ => return Err(refused_export(&format!("column {name:?} is repeated"))),
            }
        }
        let completeness = if capture.fresh_until.is_some() {
            capture.completeness.unwrap_or(SourceCompleteness::Partial)
        } else {
            SourceCompleteness::Partial
        };
        let source = BaselineSource {
            system: self.system.clone(),
            environment: self.environment.clone(),
            captured_at: capture.captured_at,
            fresh_until: capture.fresh_until,
            completeness,
            export_digest: capture.export_digest,
        }
        .checked(Subject::ExternalBaseline)?;

        let mut first_rows = BTreeMap::new();
        let mut items = Vec::with_capacity(table.rows.len());
        for row in &table.rows {
            let setting = self
                .columns
                .setting(row, source.captured_at())
                .map_err(|cause| refused_row(row.number, &cause))?;
            if let Some(first) = first_rows.insert(setting.name.clone(), row.number) {
                return Err(refused_row(
                    row.number,
                    &format!("setting {:?} is already in row {first}", setting.name),
                ));
            }
            items.push(ConfigurationItem::of_setting(setting, &source)?);
        }
        BaselineManifest {
            baseline_id: self.baseline_id.clone(),
            revision: capture.revision,
            coverage_scope_id: self.coverage_scope_id.clone(),
            source: Some(source),
            items,
        }
        .checked()
    }
}

impl Columns {
    /// The setting of one row, or the cause why the row is not one.
    fn setting(&self, row: &ExportRow, captured_at: &Moment) -> Result<SystemSetting, String> {
        let stated = |column: &Option<String>| {
            column
                .as_ref()
                .and_then(|name| row.cells.get(name))
                .and_then(Cell::filled)
                .map(ToOwned::to_owned)
        };
        let changed_at = stated(&self.changed_at)
            .map(|text| {
                Moment::parse(&text)
                    .ok_or_else(|| format!("{text:?} is not a time with seconds and an offset"))
            })
            .transpose()?;
        if changed_at
            .as_ref()
            .is_some_and(|changed_at| changed_at.is_after(captured_at))
        {
            return Err("the setting was changed after the export was captured".to_owned());
        }
        Ok(SystemSetting {
            name: self.name(row)?,
            state: SettingState {
                content: self.content(row)?,
                version: stated(&self.version),
            },
            changed_by: stated(&self.changed_by),
            approved_by: stated(&self.approved_by),
            changed_at,
        })
    }

    /// Whether the row states an empty value, and no digest in its place.
    fn has_empty_value(&self, row: &ExportRow) -> bool {
        let is_filled = |name: &String| row.cells.get(name).and_then(Cell::filled).is_some();
        (self.value.as_ref()).is_some_and(|value| !is_filled(value))
            && !self.export_digest.as_ref().is_some_and(is_filled)
    }

    /// The texts of the `setting` columns, an empty one for a cell without text.
    fn parts<'row>(&self, row: &'row ExportRow) -> Vec<&'row str> {
        self.setting
            .iter()
            .map(|column| {
                row.cells
                    .get(column)
                    .and_then(Cell::filled)
                    .unwrap_or_default()
            })
            .collect()
    }

    fn name(&self, row: &ExportRow) -> Result<String, String> {
        let parts = self.parts(row);
        if parts.iter().all(|part| part.is_empty()) {
            return Err("the row has no setting".to_owned());
        }
        let name = parts.join(SETTING_SEPARATOR);
        // Two different rows must not join to one name: a name is taken only when
        // splitting it gives back the texts of its own row.
        if parts.len() > 1 && !name.split(SETTING_SEPARATOR).eq(parts) {
            return Err(format!(
                "a setting column contains or completes {SETTING_SEPARATOR:?}, which joins the columns"
            ));
        }
        Ok(name)
    }

    fn content(&self, row: &ExportRow) -> Result<SettingContent, String> {
        let value = self.value.as_ref().and_then(|name| row.cells.get(name));
        let digest = self
            .export_digest
            .as_ref()
            .and_then(|name| row.cells.get(name))
            .and_then(Cell::filled);
        match (value, digest) {
            (Some(value), Some(_)) if value.filled().is_some() => {
                Err("the row has a value and an export digest".to_owned())
            }
            (_, Some(digest)) if is_sha256_digest(digest) => {
                Ok(SettingContent::ExportDigest(digest.to_owned()))
            }
            (_, Some(digest)) => Err(format!("{digest:?} is not a sha256: digest")),
            (Some(value), None) if self.export_digest.is_none() || value.filled().is_some() => {
                Ok(match value {
                    Cell::Text(text) => SettingContent::Text(text.clone()),
                    Cell::Json(text) => SettingContent::Json(text.clone()),
                })
            }
            _ => Err("the row has no value".to_owned()),
        }
    }
}
