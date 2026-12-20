//! One segment's tracks as an Arrow file: a single table whose `kind` column says
//! whether a row is a picture's time, a ball or a person.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use arrow_array::{
    ArrayRef, BinaryArray, Float32Array, Int64Array, RecordBatch, UInt8Array, UInt32Array,
};
use arrow_ipc::reader::FileReader;
use arrow_ipc::writer::FileWriter;
use arrow_schema::{DataType, Field, Schema};
use vball_core::tracks::{BallRow, Look, PersonRow, Tracks};

const TIME: u8 = 0;
const BALL: u8 = 1;
const PERSON: u8 = 2;

#[derive(Default)]
struct Columns<'a> {
    /// Empty except for people.
    look: Vec<&'a [u8]>,
    kind: Vec<u8>,
    frame: Vec<u32>,
    t_ms: Vec<i64>,
    source: Vec<u8>,
    votes: Vec<u8>,
    values: [Vec<f32>; 5],
}

impl Columns<'_> {
    fn push(&mut self, kind: u8, frame: u32, t_ms: i64, source: u8, votes: u8, values: [f32; 5]) {
        self.kind.push(kind);
        self.frame.push(frame);
        self.t_ms.push(t_ms);
        self.source.push(source);
        self.votes.push(votes);
        self.look.push(&[]);
        for (column, v) in self.values.iter_mut().zip(values) {
            column.push(v);
        }
    }
}

const FLOATS: [&str; 5] = ["x1", "y1", "x2", "y2", "score"];

fn schema() -> Schema {
    let field = |name: &str, kind: DataType| Field::new(name, kind, false);
    let mut fields = vec![
        field("kind", DataType::UInt8),
        field("frame", DataType::UInt32),
        field("t_ms", DataType::Int64),
        field("source", DataType::UInt8),
        field("votes", DataType::UInt8),
    ];
    fields.extend(FLOATS.iter().map(|n| field(n, DataType::Float32)));
    fields.push(field("look", DataType::Binary));
    Schema::new(fields)
}

pub fn write(path: &Path, tracks: &Tracks) -> Result<()> {
    let mut c = Columns::default();
    let time = |frame: u32| tracks.times_ms.get(frame as usize).copied().unwrap_or(0);
    for (i, &t) in tracks.times_ms.iter().enumerate() {
        c.push(TIME, i as u32, t, 0, 0, [0.0; 5]);
    }
    for b in &tracks.balls {
        let values = [b.x, b.y, 0.0, 0.0, b.score];
        c.push(BALL, b.frame, time(b.frame), b.source, b.votes, values);
    }
    for p in &tracks.people {
        let values = [p.x1, p.y1, p.x2, p.y2, p.score];
        c.push(PERSON, p.frame, time(p.frame), 0, 0, values);
        *c.look.last_mut().context("just pushed")? = &p.look;
    }
    let schema = Arc::new(schema());
    let mut columns: Vec<ArrayRef> = vec![
        Arc::new(UInt8Array::from(c.kind)),
        Arc::new(UInt32Array::from(c.frame)),
        Arc::new(Int64Array::from(c.t_ms)),
        Arc::new(UInt8Array::from(c.source)),
        Arc::new(UInt8Array::from(c.votes)),
    ];
    for v in c.values {
        columns.push(Arc::new(Float32Array::from(v)));
    }
    columns.push(Arc::new(BinaryArray::from(c.look)));
    let batch = RecordBatch::try_new(schema.clone(), columns)?;
    let file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
    let mut writer = FileWriter::try_new(file, &schema)?;
    writer.write(&batch)?;
    writer.finish()?;
    writer.into_inner()?.sync_all()?;
    Ok(())
}

fn column<T: 'static>(batch: &RecordBatch, i: usize) -> Result<&T> {
    batch
        .column(i)
        .as_any()
        .downcast_ref::<T>()
        .context("unexpected column type in a tracks file")
}

pub fn read(path: &Path) -> Result<Tracks> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut out = Tracks::default();
    for batch in FileReader::try_new(file, None)? {
        let batch = batch?;
        // Files from before appearance was saved have one column fewer.
        let now = schema();
        let columns = batch.num_columns();
        anyhow::ensure!(
            columns >= now.fields().len() - 1
                && batch
                    .schema()
                    .fields()
                    .iter()
                    .eq(now.fields().iter().take(columns)),
            "{} has another layout",
            path.display()
        );
        let kind: &UInt8Array = column(&batch, 0)?;
        let frame: &UInt32Array = column(&batch, 1)?;
        let t_ms: &Int64Array = column(&batch, 2)?;
        let source: &UInt8Array = column(&batch, 3)?;
        let votes: &UInt8Array = column(&batch, 4)?;
        let v: Vec<&Float32Array> = (5..10).map(|i| column(&batch, i)).collect::<Result<_>>()?;
        let look: Option<&BinaryArray> = (columns > 10).then(|| column(&batch, 10)).transpose()?;
        for i in 0..batch.num_rows() {
            match kind.value(i) {
                TIME => out.times_ms.push(t_ms.value(i)),
                BALL => out.balls.push(BallRow {
                    frame: frame.value(i),
                    source: source.value(i),
                    x: v[0].value(i),
                    y: v[1].value(i),
                    score: v[4].value(i),
                    votes: votes.value(i),
                }),
                PERSON => out.people.push(PersonRow {
                    frame: frame.value(i),
                    x1: v[0].value(i),
                    y1: v[1].value(i),
                    x2: v[2].value(i),
                    y2: v[3].value(i),
                    score: v[4].value(i),
                    look: match look {
                        Some(l) => Look::try_from(l.value(i)).with_context(|| {
                            format!("a short description in {}", path.display())
                        })?,
                        None => [0; vball_core::tracks::LOOK],
                    },
                }),
                other => anyhow::bail!("unknown row kind {other} in {}", path.display()),
            }
        }
    }
    Ok(out)
}
