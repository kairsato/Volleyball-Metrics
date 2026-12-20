//! The touch record as tables: CSV for spreadsheets, Parquet for analysis.

use std::sync::Arc;

use anyhow::Result;
use arrow_array::{ArrayRef, Float32Array, Int64Array, RecordBatch, StringArray, UInt32Array};
use parquet::arrow::ArrowWriter;

use crate::{Act, Record};

/// One cell of the table.
enum Cell {
    Int(i64),
    Small(u32),
    Real(Option<f32>),
    Text(String),
}

fn row(record: &Record, act: &Act) -> Vec<(&'static str, Cell)> {
    let rally = &record.rallies[act.rally as usize];
    let name = record
        .members
        .iter()
        .find(|m| m.key == act.player)
        .map_or(String::new(), |m| m.name.clone());
    let action = match act.action {
        crate::Action::Serve => "serve",
        crate::Action::Reception => "reception",
        crate::Action::Set => "set",
        crate::Action::Attack => "attack",
        crate::Action::Block => "block",
        crate::Action::Dig => "dig",
        crate::Action::FreeBall => "free ball",
    };
    vec![
        ("video", Cell::Int(rally.video)),
        ("set", Cell::Small(rally.set)),
        ("rally", Cell::Small(act.rally + 1)),
        ("touch", Cell::Small(act.n + 1)),
        ("time_ms", Cell::Int(act.t_ms)),
        ("team", Cell::Small(u32::from(act.team))),
        ("player", Cell::Text(name)),
        ("action", Cell::Text(action.to_string())),
        (
            "grade",
            Cell::Text(act.grade.map_or(String::new(), |g| g.symbol().to_string())),
        ),
        ("from_x_m", Cell::Real(act.from.map(|p| p[0]))),
        ("from_y_m", Cell::Real(act.from.map(|p| p[1]))),
        ("to_x_m", Cell::Real(act.to.map(|p| p[0]))),
        ("to_y_m", Cell::Real(act.to.map(|p| p[1]))),
        ("contact_height_m", Cell::Real(act.contact_m)),
        ("speed_mps", Cell::Real(act.speed_mps)),
        ("pass_rating", Cell::Real(act.pass.map(f32::from))),
        ("points_added", Cell::Real(act.points_added)),
        ("confidence", Cell::Real(Some(act.sure))),
        ("served_by_team", Cell::Small(u32::from(rally.served))),
        ("rally_won_by_team", Cell::Small(u32::from(rally.won))),
    ]
}

/// A field as CSV wants it. A leading `=`, `+`, `-` or `@` in text would be run
/// as a formula by a spreadsheet, so it is kept as text.
fn quoted(text: &str) -> String {
    let safe = if text.starts_with(['=', '+', '-', '@']) {
        format!("'{text}")
    } else {
        text.to_string()
    };
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

pub fn csv(record: &Record) -> String {
    let mut out = String::new();
    for (i, act) in record.acts.iter().enumerate() {
        let cells = row(record, act);
        if i == 0 {
            let names: Vec<&str> = cells.iter().map(|c| c.0).collect();
            out.push_str(&names.join(","));
            out.push('\n');
        }
        let values: Vec<String> = cells
            .into_iter()
            .map(|(_, c)| match c {
                Cell::Int(v) => v.to_string(),
                Cell::Small(v) => v.to_string(),
                Cell::Real(v) => v.map_or(String::new(), |v| format!("{v:.3}")),
                // A grade is one of six marks, never a formula.
                Cell::Text(v) if v.chars().count() == 1 => v,
                Cell::Text(v) => quoted(&v),
            })
            .collect();
        out.push_str(&values.join(","));
        out.push('\n');
    }
    out
}

pub fn parquet(record: &Record) -> Result<Vec<u8>> {
    let rows: Vec<Vec<(&str, Cell)>> = record.acts.iter().map(|a| row(record, a)).collect();
    let Some(first) = rows.first() else {
        anyhow::bail!("there are no touches to export");
    };
    let columns: Vec<(&str, ArrayRef)> = (0..first.len())
        .map(|k| {
            let cells = rows.iter().map(|r| &r[k].1);
            let array: ArrayRef = match &first[k].1 {
                Cell::Int(_) => Arc::new(Int64Array::from_iter_values(cells.map(|c| match c {
                    Cell::Int(v) => *v,
                    _ => 0,
                }))),
                Cell::Small(_) => Arc::new(UInt32Array::from_iter_values(cells.map(|c| match c {
                    Cell::Small(v) => *v,
                    _ => 0,
                }))),
                Cell::Real(_) => Arc::new(Float32Array::from_iter(cells.map(|c| match c {
                    Cell::Real(v) => *v,
                    _ => None,
                }))),
                Cell::Text(_) => Arc::new(StringArray::from_iter_values(cells.map(|c| match c {
                    Cell::Text(v) => v.as_str(),
                    _ => "",
                }))),
            };
            (first[k].0, array)
        })
        .collect();
    let batch = RecordBatch::try_from_iter(columns)?;
    let mut out = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut out, batch.schema(), None)?;
    writer.write(&batch)?;
    writer.close()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acts::tests::{act, rally};
    use crate::{Action, Grade, Member};

    fn record() -> Record {
        let mut a = act(0, 0, 1, 1, Action::Serve);
        a.grade = Some(Grade::Error);
        Record {
            rallies: vec![rally(0, 1, 2, 1)],
            acts: vec![a],
            members: vec![Member {
                key: 1,
                name: "=HYPERLINK(\"x\"), Sam".to_string(),
                team: 1,
            }],
        }
    }

    #[test]
    fn a_name_cannot_become_a_spreadsheet_formula() {
        let out = csv(&record());
        let line = out.lines().nth(1).unwrap();
        assert!(line.contains("\"'=HYPERLINK(\"\"x\"\"), Sam\""), "{line}");
        assert!(line.contains(",serve,=,"), "{line}");
    }

    #[test]
    fn parquet_is_written() {
        let out = parquet(&record()).unwrap();
        assert_eq!(&out[..4], b"PAR1");
    }
}
