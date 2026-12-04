//! Tests of whole Pixie files: what the writer produces, what the reader
//! accepts, and what it refuses.

use super::writer::write_file_in_chunks_of;
use super::*;
use crate::tid::utils::{wrap_to_i64, wrap_to_u64};
use crate::timeseries::Timeseries;
use std::fs;

/// A per-process scratch file, removed when dropped.
struct Scratch(String);

impl Scratch {
    fn new(name: &str) -> Scratch {
        Scratch(
            std::env::temp_dir()
                .join(format!("kalix_pixie_{}_{}", std::process::id(), name))
                .to_string_lossy()
                .to_string(),
        )
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

const DAY: u64 = 86_400;
const START_2020: i64 = 1_577_836_800;

fn series(name: &str, start: i64, step: u64, values: Vec<f64>) -> Timeseries {
    let mut ts = Timeseries::new(step);
    ts.name = name.to_string();
    ts.start_timestamp = wrap_to_u64(start);
    ts.values = values;
    ts
}

fn wave(len: usize, scale: f64) -> Vec<f64> {
    (0..len).map(|i| if i % 5 == 0 { 0.0 } else { (i as f64 * 0.13).sin() * scale }).collect()
}

fn assert_same(read: &Timeseries, written: &Timeseries) {
    assert_eq!(read.name, written.name);
    assert_eq!(read.step_size, written.step_size, "step of '{}'", written.name);
    assert_eq!(read.values.len(), written.values.len(), "length of '{}'", written.name);
    if !written.values.is_empty() {
        assert_eq!(read.start_timestamp, written.start_timestamp, "start of '{}'", written.name);
    }
    let same = read.values.iter().zip(&written.values).all(|(a, b)| a.to_bits() == b.to_bits());
    assert!(same, "values of '{}'", written.name);
}

// ----- Building a file by hand, from the layout in docs/pixie-format.md -----

fn with_crc(mut bytes: Vec<u8>) -> Vec<u8> {
    let crc = crc32fast::hash(&bytes);
    bytes.extend_from_slice(&crc.to_le_bytes());
    bytes
}

fn header_bytes(step: u64) -> Vec<u8> {
    let mut bytes = b"PIXIE\0".to_vec();
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&step.to_le_bytes());
    with_crc(bytes)
}

fn define_bytes(name: &str) -> Vec<u8> {
    let mut bytes = vec![1u8];
    bytes.extend_from_slice(&(name.len() as u32).to_le_bytes());
    bytes.extend_from_slice(name.as_bytes());
    with_crc(bytes)
}

/// A chunk whose blocks are given as (series, codec id, block bytes).
fn chunk_bytes(start: i64, steps: u32, blocks: &[(u32, u8, Vec<u8>)]) -> Vec<u8> {
    let mut bytes = vec![2u8];
    bytes.extend_from_slice(&start.to_le_bytes());
    bytes.extend_from_slice(&steps.to_le_bytes());
    bytes.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
    for (number, codec, block) in blocks {
        bytes.extend_from_slice(&number.to_le_bytes());
        bytes.push(*codec);
        bytes.extend_from_slice(&(block.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&crc32fast::hash(block).to_le_bytes());
    }
    let mut bytes = with_crc(bytes);
    for (_, _, block) in blocks {
        bytes.extend_from_slice(block);
    }
    bytes
}

fn raw_block(values: &[f64]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn open_bytes(name: &str, bytes: &[u8]) -> Result<Vec<Timeseries>, PixieError> {
    let file = Scratch::new(name);
    fs::write(&file.0, bytes).unwrap();
    read_all_series(&file.0)
}

fn refusal(name: &str, bytes: &[u8]) -> String {
    match open_bytes(name, bytes) {
        Ok(_) => panic!("{name}: the file was accepted"),
        Err(e) => e.to_string(),
    }
}

// ----- Round trips -----

#[test]
fn series_round_trip_under_every_codec() {
    let written = [
        series("node.dam.volume", START_2020, DAY, wave(3000, 80_000.0)),
        series("node.gauge.flow", START_2020, DAY, wave(3000, 12.5)),
        series("with, comma and ünïcode", START_2020, DAY, vec![f64::NAN; 3000]),
    ];
    let refs: Vec<&Timeseries> = written.iter().collect();
    for codec in Codec::ALL {
        let file = Scratch::new(&format!("round_{}.pxy", codec.name()));
        write_file(&file.0, &refs, codec).unwrap();
        let read = read_all_series(&file.0).unwrap();
        assert_eq!(read.len(), written.len());
        for (r, w) in read.iter().zip(&written) {
            assert_same(r, w);
        }
        let opened = PixieFile::open(&file.0).unwrap();
        assert_eq!(opened.step_size(), DAY);
        for entry in opened.series() {
            assert_eq!(entry.codec_ids(), vec![codec.id()]);
            assert_eq!(entry.start(), Some(START_2020));
            assert_eq!(entry.len(), 3000);
        }
    }
}

#[test]
fn the_writer_matches_the_documented_layout() {
    let a = series("a", START_2020, DAY, vec![1.0, 2.5]);
    let b = series("bb", START_2020, DAY, vec![-0.0, f64::INFINITY]);
    let file = Scratch::new("layout.pxy");
    write_file(&file.0, &[&a, &b], Codec::Raw).unwrap();

    let mut expected = header_bytes(DAY);
    expected.extend(define_bytes("a"));
    expected.extend(define_bytes("bb"));
    expected.extend(chunk_bytes(
        START_2020,
        2,
        &[(0, 0, raw_block(&a.values)), (1, 0, raw_block(&b.values))],
    ));
    assert_eq!(fs::read(&file.0).unwrap(), expected);
}

#[test]
fn a_negative_start_round_trips() {
    let old = series("flow", -2_524_521_600, DAY, wave(40, 3.0)); // 1890-01-01
    let file = Scratch::new("negative.pxy");
    write_file(&file.0, &[&old], Codec::DEFAULT).unwrap();
    let read = read_all_series(&file.0).unwrap();
    assert_same(&read[0], &old);
    assert_eq!(wrap_to_i64(read[0].start_timestamp), -2_524_521_600);
}

#[test]
fn series_with_different_extents_share_a_file() {
    let long = series("long", START_2020, DAY, wave(100, 1.0));
    let late = series("late", START_2020 + 30 * DAY as i64, DAY, wave(20, 2.0));
    let empty = series("empty", 0, DAY, vec![]);
    let twin = series("twin", START_2020, DAY, wave(100, 5.0));
    let file = Scratch::new("extents.pxy");
    write_file(&file.0, &[&long, &late, &empty, &twin], Codec::Px1).unwrap();
    let read = read_all_series(&file.0).unwrap();
    for (r, w) in read.iter().zip([&long, &late, &empty, &twin]) {
        assert_same(r, w);
    }
    assert!(PixieFile::open(&file.0).unwrap().series()[2].start().is_none());
}

#[test]
fn a_file_with_no_series_round_trips() {
    let file = Scratch::new("none.pxy");
    write_file(&file.0, &[], Codec::DEFAULT).unwrap();
    assert!(read_all_series(&file.0).unwrap().is_empty());
}

#[test]
fn a_long_series_is_split_into_chunks_and_read_back_whole() {
    let a = series("a", START_2020, DAY, wave(10_000, 7.0));
    let b = series("b", START_2020, DAY, wave(10_000, 9.0));
    let file = Scratch::new("split.pxy");
    // Room for two series of 4096 steps per chunk: three chunks.
    write_file_in_chunks_of(&file.0, &[&a, &b], Codec::Lz4s, 2 * 8 * 4096).unwrap();
    let opened = PixieFile::open(&file.0).unwrap();
    assert_eq!(opened.series()[0].blocks_for_test(), 3);
    let read = opened.read_all().unwrap();
    assert_same(&read[0], &a);
    assert_same(&read[1], &b);
}

#[test]
fn one_series_is_read_by_name() {
    let a = series("a", START_2020, DAY, wave(500, 1.0));
    let b = series("b", START_2020, DAY, wave(500, 2.0));
    let file = Scratch::new("by_name.pxy");
    write_file(&file.0, &[&a, &b], Codec::DEFAULT).unwrap();
    assert_same(&read_series(&file.0, "b").unwrap(), &b);
    let beyond = PixieFile::open(&file.0).unwrap().read_series(2).err().unwrap().to_string();
    assert!(beyond.contains("has 2 series"), "{beyond}");
    let missing = read_series(&file.0, "c").err().unwrap().to_string();
    assert!(missing.contains("no series named 'c'"), "{missing}");
}

// ----- Appending -----

#[test]
fn chunks_appended_one_at_a_time_read_back_as_whole_series() {
    let flow = wave(2500, 4.0);
    let level = wave(2500, 0.5);
    let late = wave(1500, 9.0);
    let file = Scratch::new("append.pxy");
    let mut writer = PixieWriter::new(fs::File::create(&file.0).unwrap(), DAY).unwrap();
    assert_eq!(writer.define("flow").unwrap(), 0);
    assert_eq!(writer.define("level").unwrap(), 1);
    // Chunks of unequal length, a codec per chunk, and a series defined part-way.
    let cuts = [(0, 1000, Codec::Lz4s), (1000, 1001, Codec::Px1), (1001, 2500, Codec::Raw)];
    for (from, to, codec) in cuts {
        let start = START_2020 + from as i64 * DAY as i64;
        let mut blocks: Vec<(u32, &[f64])> = vec![(0, &flow[from..to]), (1, &level[from..to])];
        if from == 1000 {
            assert_eq!(writer.define("late").unwrap(), 2);
        }
        if from >= 1000 {
            blocks.push((2, &late[from - 1000..to - 1000]));
        }
        writer.write_chunk(start, &blocks, codec).unwrap();
    }
    writer.finish().unwrap();

    let opened = PixieFile::open(&file.0).unwrap();
    assert_eq!(opened.series()[0].codec_ids(), vec![2, 1, 0]);
    let read = opened.read_all().unwrap();
    assert_same(&read[0], &series("flow", START_2020, DAY, flow));
    assert_same(&read[1], &series("level", START_2020, DAY, level));
    assert_same(&read[2], &series("late", START_2020 + 1000 * DAY as i64, DAY, late));
}

#[test]
fn the_writer_refuses_chunks_that_break_the_rules() {
    let mut writer = PixieWriter::new(Vec::new(), DAY).unwrap();
    writer.define("a").unwrap();
    writer.define("b").unwrap();
    let (one, two) = ([1.0], [1.0, 2.0]);
    let mut refused = |start: i64, blocks: &[(u32, &[f64])]| {
        writer.write_chunk(start, blocks, Codec::Raw).err().expect("refused").to_string()
    };
    assert!(refused(0, &[]).contains("no series"));
    assert!(refused(0, &[(0, &[])]).contains("0 steps"));
    assert!(refused(0, &[(0, &two), (1, &one)]).contains("1 values"));
    assert!(refused(0, &[(1, &one), (0, &one)]).contains("out of order"));
    assert!(refused(0, &[(0, &one), (0, &one)]).contains("out of order"));
    assert!(refused(0, &[(2, &one)]).contains("not defined"));
    // Nothing above was written, so series 0 can still start anywhere.
    writer.write_chunk(0, &[(0, &two)], Codec::Raw).unwrap();
    let gap = writer.write_chunk(3 * DAY as i64, &[(0, &one)], Codec::Raw).err().unwrap().to_string();
    assert!(gap.contains("continues at 172800"), "{gap}");
    writer.write_chunk(2 * DAY as i64, &[(0, &one)], Codec::Raw).unwrap();
}

// ----- Appending whole series to a file -----

fn day(n: i64) -> i64 {
    START_2020 + n * DAY as i64
}

#[test]
fn append_extends_the_series_a_file_holds_and_adds_the_ones_it_does_not() {
    let flow = wave(300, 4.0);
    let level = wave(300, 0.5);
    let late = wave(100, 9.0);
    let file = Scratch::new("append_file.pxy");
    write_file(&file.0, &[&series("flow", day(0), DAY, flow[..200].to_vec()), &series("level", day(0), DAY, level[..200].to_vec())], Codec::Lz4s).unwrap();
    let before = fs::read(&file.0).unwrap();

    // Given in another order than the file's, with a new series between them.
    append_file(
        &file.0,
        &[
            &series("level", day(200), DAY, level[200..].to_vec()),
            &series("late", day(200), DAY, late.clone()),
            &series("flow", day(200), DAY, flow[200..].to_vec()),
        ],
        Codec::Px1,
    )
    .unwrap();

    let after = fs::read(&file.0).unwrap();
    assert_eq!(after[..before.len()], before[..], "what the file held is untouched");
    let opened = PixieFile::open(&file.0).unwrap();
    assert_eq!(opened.series()[0].codec_ids(), vec![2, 1]);
    let read = opened.read_all().unwrap();
    assert_eq!(read.len(), 3);
    assert_same(&read[0], &series("flow", day(0), DAY, flow));
    assert_same(&read[1], &series("level", day(0), DAY, level));
    assert_same(&read[2], &series("late", day(200), DAY, late));
}

#[test]
fn append_to_a_file_that_does_not_exist_writes_it() {
    let a = series("a", day(0), DAY, wave(40, 1.0));
    let appended = Scratch::new("append_new.pxy");
    let written = Scratch::new("append_new_reference.pxy");
    append_file(&appended.0, &[&a], Codec::DEFAULT).unwrap();
    write_file(&written.0, &[&a], Codec::DEFAULT).unwrap();
    assert_eq!(fs::read(&appended.0).unwrap(), fs::read(&written.0).unwrap());
}

#[test]
fn append_to_a_file_that_does_not_exist_follows_the_rules_of_append() {
    let file = Scratch::new("append_new_rules.pxy");
    let refused = |given: &[&Timeseries]| {
        let message = append_file(&file.0, given, Codec::DEFAULT).err().expect("refused").to_string();
        assert!(fs::metadata(&file.0).is_err(), "a file was left: {message}");
        message
    };
    let twice = refused(&[&series("b", day(0), DAY, vec![1.0]), &series("b", day(1), DAY, vec![2.0])]);
    assert_eq!(twice, "cannot append: series 'b' is given twice");
    let steps = refused(&[&series("a", day(0), DAY, vec![1.0, 2.0]), &series("b", day(0), 3600, vec![1.0, 2.0])]);
    assert_eq!(steps, "cannot append: the file has a step of 86400s, and series 'b' has a step of 3600s");
    let range = refused(&[&series("ok", day(0), DAY, vec![1.0]), &series("x", i64::MAX - 10, DAY, vec![1.0, 2.0])]);
    assert_eq!(range, "cannot append: series 'x' ends beyond the range of a timestamp");

    // A value with no step takes the step of the first series that shows one, wherever it is given.
    append_file(&file.0, &[&series("one", day(4), 0, vec![9.0]), &series("a", day(0), DAY, vec![1.0, 2.0])], Codec::DEFAULT).unwrap();
    assert_eq!(PixieFile::open(&file.0).unwrap().step_size(), DAY);
    append_file(&file.0, &[&series("one", day(5), DAY, vec![10.0, 11.0])], Codec::DEFAULT).unwrap();
    assert_same(&read_all_series(&file.0).unwrap()[0], &series("one", day(4), DAY, vec![9.0, 10.0, 11.0]));
}

#[test]
fn appending_a_step_at_a_time_gives_the_whole_series() {
    let values = wave(30, 2.0);
    let file = Scratch::new("append_steps.pxy");
    write_file(&file.0, &[&series("a", day(0), DAY, values[..2].to_vec())], Codec::DEFAULT).unwrap();
    for (i, value) in values.iter().enumerate().skip(2) {
        // One value shows no step, so it is given with none and takes the file's.
        append_file(&file.0, &[&series("a", day(i as i64), 0, vec![*value])], Codec::DEFAULT).unwrap();
    }
    assert_same(&read_all_series(&file.0).unwrap()[0], &series("a", day(0), DAY, values));
}

#[test]
fn append_never_replaces_or_leaves_a_gap_and_a_refusal_leaves_the_file_as_it_was() {
    let file = Scratch::new("append_refused.pxy");
    write_file(
        &file.0,
        &[&series("a", day(0), DAY, wave(10, 1.0)), &series("empty", day(0), DAY, vec![])],
        Codec::DEFAULT,
    )
    .unwrap();
    let before = fs::read(&file.0).unwrap();
    let refused = |given: &[&Timeseries]| {
        let message = append_file(&file.0, given, Codec::DEFAULT).err().expect("refused").to_string();
        assert_eq!(fs::read(&file.0).unwrap(), before, "the file changed: {message}");
        message
    };

    let overlap = refused(&[&series("a", day(9), DAY, vec![1.0, 2.0])]);
    assert_eq!(
        overlap,
        "cannot append: series 'a' has values to 2020-01-10 and the values to append start at 2020-01-10. \
         A Pixie file is only extended, and no value in it is replaced"
    );
    let before_start = refused(&[&series("a", day(-5), DAY, vec![1.0])]);
    assert!(before_start.contains("start at 2019-12-27"), "{before_start}");
    let gap = refused(&[&series("a", day(11), DAY, vec![1.0, 2.0])]);
    assert_eq!(
        gap,
        "cannot append: series 'a' has values to 2020-01-10 and the values to append start at 2020-01-12, \
         which leaves a gap. They must start at 2020-01-11"
    );

    let step = refused(&[&series("b", day(0), 3600, vec![1.0, 2.0])]);
    assert!(step.contains("the file has a step of 86400s, and series 'b' has a step of 3600s"), "{step}");
    let twice = refused(&[&series("b", day(0), DAY, vec![1.0]), &series("b", day(1), DAY, vec![2.0])]);
    assert!(twice.contains("series 'b' is given twice"), "{twice}");

    // The second series is refused after the first was found good: nothing is written for either.
    let second = refused(&[&series("a", day(10), DAY, vec![1.0]), &series("a2", day(0), 3600, vec![1.0, 2.0])]);
    assert!(second.contains("series 'a2'"), "{second}");

    // An empty series of the file can start anywhere, and no values is nothing to append.
    append_file(&file.0, &[&series("a", day(0), DAY, vec![])], Codec::DEFAULT).unwrap();
    assert_eq!(fs::read(&file.0).unwrap(), before);
    append_file(&file.0, &[&series("empty", day(500), DAY, vec![7.0, 8.0])], Codec::DEFAULT).unwrap();
    assert_same(&read_all_series(&file.0).unwrap()[1], &series("empty", day(500), DAY, vec![7.0, 8.0]));
}

#[test]
fn append_refuses_a_name_the_file_holds_twice() {
    let mut bytes = header_bytes(DAY);
    bytes.extend(define_bytes("twin"));
    bytes.extend(define_bytes("twin"));
    let file = Scratch::new("append_twins.pxy");
    fs::write(&file.0, &bytes).unwrap();
    let message = append_file(&file.0, &[&series("twin", day(0), DAY, vec![1.0])], Codec::DEFAULT).err().unwrap().to_string();
    assert!(message.contains("more than one series named 'twin'"), "{message}");
    assert_eq!(fs::read(&file.0).unwrap(), bytes);
    // Another name is not affected by them.
    append_file(&file.0, &[&series("other", day(0), DAY, vec![1.0])], Codec::DEFAULT).unwrap();
    assert_eq!(read_all_series(&file.0).unwrap().len(), 3);
}

#[test]
fn a_series_past_the_range_of_a_timestamp_is_refused_before_anything_is_written() {
    let file = Scratch::new("append_cut_back.pxy");
    write_file(&file.0, &[&series("a", day(0), DAY, wave(10, 1.0))], Codec::DEFAULT).unwrap();
    let before = fs::read(&file.0).unwrap();
    // The last series is refused with the names and dates, before 'a' is
    // extended or 'new' is defined.
    let failed = append_file(
        &file.0,
        &[
            &series("a", day(10), DAY, vec![1.0, 2.0]),
            &series("new", day(0), DAY, vec![3.0]),
            &series("impossible", i64::MAX - 10, DAY, vec![1.0, 2.0]),
        ],
        Codec::DEFAULT,
    )
    .err()
    .unwrap()
    .to_string();
    assert_eq!(failed, "cannot append: series 'impossible' ends beyond the range of a timestamp");
    assert_eq!(fs::read(&file.0).unwrap(), before);

    // With no file, nothing is started from series that hold no values.
    let missing = Scratch::new("append_nothing.pxy");
    for given in [vec![], vec![series("e", day(0), 0, vec![])]] {
        let refs: Vec<&Timeseries> = given.iter().collect();
        let nothing = append_file(&missing.0, &refs, Codec::DEFAULT).err().unwrap().to_string();
        assert_eq!(nothing, "cannot append: there is no file, and no values to start one with");
        assert!(fs::metadata(&missing.0).is_err());
    }
}

#[test]
fn append_to_a_file_with_an_unknown_step_adds_series_of_one_value_only() {
    let file = Scratch::new("append_no_step.pxy");
    write_file(&file.0, &[&series("a", day(0), 0, vec![1.0])], Codec::DEFAULT).unwrap();
    append_file(&file.0, &[&series("b", day(3), 0, vec![2.0])], Codec::DEFAULT).unwrap();
    assert_eq!(read_all_series(&file.0).unwrap().len(), 2);
    let refused = |one: Timeseries| append_file(&file.0, &[&one], Codec::DEFAULT).err().expect("refused").to_string();
    let second = refused(series("a", day(1), 0, vec![2.0]));
    assert_eq!(
        second,
        "cannot append: series 'a' already has a value, and the file has an unknown step size. \
         A file has no step size when it is written from one value at most for each series. \
         Write it again from two or more values to give it one"
    );
    let stepped = refused(series("c", day(0), DAY, vec![1.0, 2.0]));
    assert!(stepped.contains("the file has an unknown step size, and series 'c' has a step of 86400s"), "{stepped}");
}

#[test]
fn append_to_a_file_with_a_step_too_large_for_64_bit_products_does_not_overflow() {
    let step = (1u64 << 62) + 5;
    let file = Scratch::new("append_huge_step.pxy");
    write_file(&file.0, &[&series("a", i64::MIN, step, vec![1.0, 2.0, 3.0])], Codec::Raw).unwrap();
    let opened = PixieFile::open(&file.0).unwrap();
    assert_eq!(opened.series()[0].end(step), Some((i64::MIN as i128 + 3 * step as i128) as i64));
    assert!(opened.listing().contains("1 series"));
    let before = fs::read(&file.0).unwrap();
    let message = append_file(&file.0, &[&series("a", 0, step, vec![4.0])], Codec::Raw).err().unwrap().to_string();
    assert!(message.contains("no value in it is replaced"), "{message}");
    assert_eq!(fs::read(&file.0).unwrap(), before);
}

#[test]
fn append_refuses_a_file_that_ends_inside_a_record() {
    let values = wave(40, 1.0);
    let file = Scratch::new("append_part_record.pxy");
    write_file(&file.0, &[&series("a", day(0), DAY, values[..10].to_vec())], Codec::DEFAULT).unwrap();
    let whole = fs::read(&file.0).unwrap();
    append_file(&file.0, &[&series("a", day(10), DAY, values[10..20].to_vec())], Codec::DEFAULT).unwrap();
    // The second append was stopped three bytes before its end.
    let mut bytes = fs::read(&file.0).unwrap();
    bytes.truncate(bytes.len() - 3);
    fs::write(&file.0, &bytes).unwrap();
    let part = (bytes.len() - whole.len()) as u64;

    let opened = PixieFile::open(&file.0).unwrap();
    assert_eq!(opened.incomplete_bytes(), part);
    assert!(opened.listing().contains(&format!("Its last {part} bytes are part of that record and are not read")));
    assert_same(&opened.read_all().unwrap()[0], &series("a", day(0), DAY, values[..10].to_vec()));

    // Cutting the part record off is not append's to do: a damaged length
    // can make whole records look like one. The file is left as it is.
    let refused = append_file(&file.0, &[&series("a", day(10), DAY, values[10..].to_vec())], Codec::DEFAULT).err().unwrap().to_string();
    assert_eq!(
        refused,
        format!(
            "cannot append: the file ends inside a record, and its last {part} bytes are part of that record. \
             Write the file again from what it holds, which kalix convert does, and append to that"
        )
    );
    assert_eq!(fs::read(&file.0).unwrap(), bytes);
}

/// A changed length in the first define makes the rest of the file read as a
/// part record. An append must not take that reading and cut the file back.
#[test]
fn append_does_not_cut_a_file_whose_damage_reads_as_a_part_record() {
    let file = Scratch::new("append_damaged_length.pxy");
    write_file(&file.0, &[&series("a", day(0), DAY, wave(500, 1.0)), &series("b", day(0), DAY, wave(500, 2.0))], Codec::DEFAULT).unwrap();
    let mut bytes = fs::read(&file.0).unwrap();
    bytes[23] ^= 1; // the high bits of the first define's name length
    fs::write(&file.0, &bytes).unwrap();
    let opened = PixieFile::open(&file.0).unwrap();
    assert_eq!((opened.series().len(), opened.incomplete_bytes()), (0, bytes.len() as u64 - 20));
    assert!(append_file(&file.0, &[&series("c", day(0), DAY, vec![1.0])], Codec::DEFAULT).is_err());
    assert_eq!(fs::read(&file.0).unwrap(), bytes);
}

// ----- An unknown step size -----

#[test]
fn an_unknown_step_allows_one_value_per_series() {
    let single = series("single", START_2020, 0, vec![1.5]);
    let file = Scratch::new("step0.pxy");
    write_file(&file.0, &[&single], Codec::DEFAULT).unwrap();
    let read = read_all_series(&file.0).unwrap();
    assert_same(&read[0], &single);
    assert_eq!(read[0].step_size, 0);

    let double = series("double", START_2020, 0, vec![1.5, 2.5]);
    let refused = write_file(&file.0, &[&double], Codec::DEFAULT).err().unwrap().to_string();
    assert!(refused.contains("no step size"), "{refused}");

    // The reader holds the same rule, for a file some other writer produced.
    let mut bytes = header_bytes(0);
    bytes.extend(define_bytes("x"));
    bytes.extend(chunk_bytes(0, 2, &[(0, 0, raw_block(&[1.0, 2.0]))]));
    assert!(refusal("step0_two.pxy", &bytes).contains("step size is unknown"));
}

#[test]
fn series_on_different_steps_are_refused_by_name() {
    let daily = series("daily", START_2020, DAY, vec![1.0, 2.0]);
    let hourly = series("hourly", START_2020, 3600, vec![1.0, 2.0]);
    let file = Scratch::new("steps.pxy");
    let refused = write_file(&file.0, &[&daily, &hourly], Codec::DEFAULT).err().unwrap().to_string();
    assert!(refused.contains("'hourly'") && refused.contains("'daily'"), "{refused}");
    assert!(fs::metadata(&file.0).is_err(), "nothing was written");
}

// ----- Refusals -----

fn small_file(codec: Codec) -> Vec<u8> {
    let a = series("a", START_2020, DAY, wave(300, 80_000.0));
    let b = series("b", START_2020, DAY, wave(300, 1.0));
    let file = Scratch::new(&format!("small_{}.pxy", codec.name()));
    write_file_in_chunks_of(&file.0, &[&a, &b], codec, 1).unwrap();
    fs::read(&file.0).unwrap()
}

/// A file is valid after the header or any whole record. Cut anywhere else,
/// it ends inside a record: the whole records before it are read, and the
/// bytes of the part record are counted. Only a cut inside the header is refused.
#[test]
fn a_file_cut_short_reads_as_its_whole_records() {
    let a = wave(300, 80_000.0);
    let b = wave(300, 1.0);
    // The file length after each record, with the series and steps it then holds.
    let mut bytes = header_bytes(DAY);
    let header_len = bytes.len();
    let mut whole: Vec<(usize, usize, usize)> = vec![(bytes.len(), 0, 0)];
    for (count, name) in ["a", "b"].iter().enumerate() {
        bytes.extend(define_bytes(name));
        whole.push((bytes.len(), count + 1, 0));
    }
    for from in (0..300).step_by(100) {
        let start = START_2020 + (from as u64 * DAY) as i64;
        bytes.extend(chunk_bytes(
            start,
            100,
            &[(0, 0, raw_block(&a[from..from + 100])), (1, 0, raw_block(&b[from..from + 100]))],
        ));
        whole.push((bytes.len(), 2, from + 100));
    }

    let file = Scratch::new("cut.pxy");
    for len in 0..=bytes.len() {
        fs::write(&file.0, &bytes[..len]).unwrap();
        let opened = PixieFile::open(&file.0);
        if len < header_len {
            assert!(opened.is_err(), "accepted the first {len} bytes, which is not a whole header");
            continue;
        }
        let opened = opened.unwrap_or_else(|e| panic!("refused the first {len} bytes: {e}"));
        // The last whole record at or before the cut.
        let &(end, series, steps) = whole.iter().rev().find(|(end, _, _)| *end <= len).unwrap();
        assert_eq!(opened.incomplete_bytes(), (len - end) as u64, "part record after {len} bytes");
        let read = opened.read_all().unwrap();
        assert_eq!(read.len(), series, "series after {len} bytes");
        for ((one, full), name) in read.iter().zip([&a, &b]).zip(["a", "b"]) {
            assert_eq!(one.name, name);
            assert_eq!(one.values, full[..steps], "values after {len} bytes");
        }
        // A chunk the file ends inside gives a series neither a start nor values.
        for entry in opened.series() {
            assert_eq!((entry.len(), entry.start().is_some()), (steps, steps > 0), "after {len} bytes");
        }
    }
}

/// A changed byte is refused, with one exception. A change to a length can
/// make a record seem to run past the end of the file. The file then reads
/// as the whole records before it, with the rest counted as a part record.
/// No change makes a value read differently.
#[test]
fn a_changed_byte_is_refused_or_reads_as_the_whole_records_before_it() {
    for codec in Codec::ALL {
        let bytes = small_file(codec);
        let file = Scratch::new("flip.pxy");
        fs::write(&file.0, &bytes).unwrap();
        let intact = read_all_series(&file.0).unwrap();
        let mut read_short = 0;
        for at in 0..bytes.len() {
            let mut damaged = bytes.clone();
            damaged[at] ^= 0x10;
            fs::write(&file.0, &damaged).unwrap();
            let Ok(opened) = PixieFile::open(&file.0) else { continue };
            let Ok(read) = opened.read_all() else { continue };
            assert!(opened.incomplete_bytes() > 0, "{}: accepted a change at byte {at} as a whole file", codec.name());
            assert!(opened.whole_len() <= at as u64, "{}: byte {at} is inside a record that was read", codec.name());
            for (one, full) in read.iter().zip(&intact) {
                assert_eq!(one.name, full.name);
                assert_eq!(one.values, full.values[..one.values.len()], "{}: byte {at}", codec.name());
            }
            read_short += 1;
        }
        // Lengths are a small part of the file.
        assert!(read_short * 20 < bytes.len(), "{}: {read_short} of {} changes read short", codec.name(), bytes.len());
    }
}

#[test]
fn bytes_after_the_last_record_are_refused() {
    let mut bytes = header_bytes(DAY);
    bytes.extend(define_bytes("a"));
    bytes.extend(chunk_bytes(0, 1, &[(0, 0, raw_block(&[1.0]))]));
    assert_eq!(open_bytes("whole.pxy", &bytes).unwrap()[0].values, vec![1.0]);

    // A zero byte is not a record tag, and neither is the 3 of the end record
    // that an unreleased version of the format wrote.
    bytes.push(0);
    assert!(refusal("trailing.pxy", &bytes).contains("unknown record tag 0"));
    *bytes.last_mut().unwrap() = 3;
    assert!(refusal("old_end.pxy", &bytes).contains("unknown record tag 3"));
}

#[test]
fn files_that_are_not_pixie_are_refused_by_what_they_are() {
    assert!(refusal("empty.pxy", b"").contains("too short"));
    assert!(refusal("csv.pxy", b"Date,flow\n2020-01-01,1.5\n2020-01-02,2.5\n").contains("not a Pixie file"));

    let mut newer = b"PIXIE\0".to_vec();
    newer.extend_from_slice(&2u16.to_le_bytes());
    newer.extend_from_slice(&DAY.to_le_bytes());
    let message = refusal("newer.pxy", &with_crc(newer));
    assert!(message.contains("version 2"), "{message}");

    let mut unknown_tag = header_bytes(DAY);
    unknown_tag.push(9);
    assert!(refusal("tag.pxy", &unknown_tag).contains("unknown record tag 9"));

    let missing = read_all_series("/no/such/folder/x.pxy").err().unwrap();
    assert!(matches!(missing, PixieError::Io(_)), "{missing}");
}

#[test]
fn chunks_that_break_the_rules_are_refused() {
    let file_with = |chunks: Vec<Vec<u8>>| {
        let mut bytes = header_bytes(DAY);
        bytes.extend(define_bytes("a"));
        bytes.extend(define_bytes("b"));
        for chunk in chunks {
            bytes.extend(chunk);
        }
        bytes
    };
    let one = || raw_block(&[1.0]);
    let day = DAY as i64;

    let cases: Vec<(&str, Vec<Vec<u8>>, &str)> = vec![
        ("undefined", vec![chunk_bytes(0, 1, &[(1, 0, one()), (2, 0, one())])], "not defined"),
        ("too_many", vec![chunk_bytes(0, 1, &[(0, 0, one()), (1, 0, one()), (2, 0, one())])], "3 blocks"),
        ("order", vec![chunk_bytes(0, 1, &[(1, 0, one()), (0, 0, one())])], "out of order"),
        ("twice", vec![chunk_bytes(0, 1, &[(0, 0, one()), (0, 0, one())])], "out of order"),
        ("gap", vec![chunk_bytes(0, 1, &[(0, 0, one())]), chunk_bytes(2 * day, 1, &[(0, 0, one())])], "does not continue"),
        ("overlap", vec![chunk_bytes(0, 1, &[(0, 0, one())]), chunk_bytes(0, 1, &[(0, 0, one())])], "does not continue"),
        ("no_steps", vec![chunk_bytes(0, 0, &[(0, 0, vec![])])], "0 steps"),
        ("too_many_steps", vec![chunk_bytes(0, (1 << 24) + 1, &[(0, 0, one())])], "steps, outside 1 to"),
        ("past_i64", vec![chunk_bytes(i64::MAX - 5, 3, &[(0, 0, raw_block(&[1.0, 2.0, 3.0]))])], "beyond the range of a timestamp"),
        ("short_px1", vec![chunk_bytes(0, 1 << 24, &[(0, 1, vec![])])], "too short to hold 16777216 values"),
        ("short_lz4s", vec![chunk_bytes(0, 1 << 24, &[(0, 2, vec![0; 100])])], "too short to hold 16777216 values"),
        ("no_blocks", vec![chunk_bytes(0, 1, &[])], "0 blocks"),
    ];
    for (name, chunks, expected) in cases {
        let message = refusal(&format!("rule_{name}.pxy"), &file_with(chunks));
        assert!(message.contains(expected), "{name}: {message}");
    }

    // A define record after a chunk is allowed; a chunk before its define is not.
    let mut early = header_bytes(DAY);
    early.extend(chunk_bytes(0, 1, &[(0, 0, one())]));
    early.extend(define_bytes("a"));
    assert!(refusal("rule_early.pxy", &early).contains("0 series defined"));
}

#[test]
fn a_series_name_that_is_not_utf8_is_refused() {
    let mut bytes = header_bytes(DAY);
    let mut define = vec![1u8];
    define.extend_from_slice(&2u32.to_le_bytes());
    define.extend_from_slice(&[0xC3, 0x28]); // an invalid two-byte sequence
    bytes.extend(with_crc(define));
    assert!(refusal("bad_name.pxy", &bytes).contains("not valid UTF-8"));
}

/// Many chunks of an unknown codec with empty blocks claim values at 34 bytes
/// per 16 million. Reading must fail on the first block, not reserve the claim.
#[test]
fn a_file_that_claims_far_more_values_than_it_holds_is_refused_cheaply() {
    let mut bytes = header_bytes(1);
    bytes.extend(define_bytes("bomb"));
    let steps: u32 = 1 << 24;
    for chunk in 0..2000i64 {
        bytes.extend(chunk_bytes(chunk * steps as i64, steps, &[(0, 9, vec![])]));
    }
    let message = refusal("bomb.pxy", &bytes);
    assert!(message.contains("codec 9"), "{message}");
}

#[test]
fn an_unknown_codec_stops_only_the_series_that_uses_it() {
    let mut bytes = header_bytes(DAY);
    bytes.extend(define_bytes("known"));
    bytes.extend(define_bytes("future"));
    bytes.extend(chunk_bytes(0, 2, &[(0, 0, raw_block(&[1.0, 2.0])), (1, 9, vec![1, 2, 3])]));
    let file = Scratch::new("codec9.pxy");
    fs::write(&file.0, &bytes).unwrap();

    let opened = PixieFile::open(&file.0).unwrap();
    assert_eq!(opened.read_series(0).unwrap().values, vec![1.0, 2.0]);
    let message = opened.read_series(1).err().unwrap().to_string();
    assert!(message.contains("'future'") && message.contains("codec 9"), "{message}");
}

#[test]
fn a_block_that_does_not_hold_its_steps_is_refused() {
    // Raw blocks in a chunk of two steps, with correct checksums. One value is
    // too few and is refused when the records are walked. Three are too many,
    // which only the decoder can tell.
    for (values, expected) in [(vec![1.0], "too short to hold 2 values"), (vec![1.0, 2.0, 3.0], "24 bytes where 16")] {
        let mut bytes = header_bytes(DAY);
        bytes.extend(define_bytes("a"));
        bytes.extend(chunk_bytes(0, 2, &[(0, 0, raw_block(&values))]));
        let message = refusal("wrong_block.pxy", &bytes);
        assert!(message.contains("'a'") && message.contains(expected), "{message}");
    }
}

#[test]
fn the_listing_gives_one_line_per_series() {
    let flow = series("node.gauge.flow", START_2020, DAY, vec![1.0; 366]);
    let empty = series("not recorded", 0, DAY, vec![]);
    let file = Scratch::new("listing.pxy");
    write_file(&file.0, &[&flow, &empty], Codec::Raw).unwrap();
    let listing = PixieFile::open(&file.0).unwrap().listing();
    let lines: Vec<&str> = listing.lines().collect();
    assert_eq!(lines[0], format!("{}: 2 series, step 86400 s", file.0));
    assert_eq!(lines[1], "series  values  start       end         codec  bytes  name");
    assert_eq!(lines[2], "0       366     2020-01-01  2020-12-31  raw    2928   node.gauge.flow");
    assert_eq!(lines[3], "1       0       -           -           -      0      not recorded");
    assert_eq!(lines.len(), 4);
}

// ----- The fixture shared with the IDE -----

/// The values of the shared fixture. Only integer arithmetic and exact
/// conversions are used, so the IDE's test builds the same bits.
mod fixture {
    pub const START_1890: i64 = -2_524_521_600;
    pub const LEN: usize = 3000;
    pub const CUTS: [usize; 4] = [0, 1000, 1001, LEN];

    pub fn flow() -> Vec<f64> {
        (0..LEN)
            .map(|i| if i % 5 == 0 { 0.0 } else { (i % 97) as f64 * 0.37 + (i / 97) as f64 * 1e-3 })
            .collect()
    }

    pub fn level() -> Vec<f64> {
        (0..LEN)
            .map(|i| if i % 211 == 7 { f64::NAN } else { 80_000.0 + ((i * 7919) % 1000) as f64 * 1e-7 })
            .collect()
    }

    /// Unrelated bit patterns, from a xorshift generator.
    pub fn late() -> Vec<f64> {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        (0..LEN - 1000)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                f64::from_bits(state)
            })
            .collect()
    }
}

/// The fixture file: three chunks of unequal length, one per codec, with a
/// series defined part-way and a series that stays empty.
fn fixture_bytes() -> Vec<u8> {
    use fixture::*;
    let (flow, level, late) = (flow(), level(), late());
    let mut writer = PixieWriter::new(Vec::new(), DAY).unwrap();
    writer.define("node.gauge.flow").unwrap();
    writer.define("node.dam.level").unwrap();
    writer.define("never written").unwrap();
    for (cut, codec) in CUTS.windows(2).zip([Codec::Lz4s, Codec::Px1, Codec::Raw]) {
        let (from, to) = (cut[0], cut[1]);
        if from == 1000 {
            writer.define("late, with ünïcode").unwrap();
        }
        let mut blocks: Vec<(u32, &[f64])> = vec![(0, &flow[from..to]), (1, &level[from..to])];
        if from >= 1000 {
            blocks.push((3, &late[from - 1000..to - 1000]));
        }
        writer.write_chunk(START_1890 + (from as u64 * DAY) as i64, &blocks, codec).unwrap();
    }
    // One long chunk each of px1 and lz4s, so both encoders are pinned on full-size blocks.
    writer.define("flow again, px1").unwrap();
    writer.define("level again, lz4s").unwrap();
    writer.write_chunk(START_2020, &[(4, &flow)], Codec::Px1).unwrap();
    writer.write_chunk(START_2020, &[(5, &level)], Codec::Lz4s).unwrap();
    writer.finish().unwrap()
}

const FIXTURE: &str = "./src/tests/example_data/pixie/shared_fixture.pxy";

/// The committed fixture is what the writer produces today, byte for byte. The
/// IDE's `PixieFixtureTest` holds its reader and writer to the same file, so a
/// change to the format or to an encoder on either side fails one of the two.
///
/// To replace the fixture after a deliberate change, run this test with
/// `KALIX_WRITE_PIXIE_FIXTURE=1` and update the IDE to match.
#[test]
fn the_writer_reproduces_the_fixture_shared_with_the_ide() {
    let bytes = fixture_bytes();
    if std::env::var_os("KALIX_WRITE_PIXIE_FIXTURE").is_some() {
        fs::create_dir_all("./src/tests/example_data/pixie").unwrap();
        fs::write(FIXTURE, &bytes).unwrap();
    }
    let committed = fs::read(FIXTURE).expect("the shared fixture is committed");
    assert!(bytes == committed, "the writer no longer produces the shared fixture");
}

#[test]
fn the_shared_fixture_reads_back_as_the_values_it_was_built_from() {
    use fixture::*;
    let read = read_all_series(FIXTURE).unwrap();
    let late_start = START_1890 + 1000 * DAY as i64;
    let expected = [
        series("node.gauge.flow", START_1890, DAY, flow()),
        series("node.dam.level", START_1890, DAY, level()),
        series("never written", 0, DAY, vec![]),
        series("late, with ünïcode", late_start, DAY, late()),
        series("flow again, px1", START_2020, DAY, flow()),
        series("level again, lz4s", START_2020, DAY, level()),
    ];
    assert_eq!(read.len(), expected.len());
    for (r, w) in read.iter().zip(&expected) {
        assert_same(r, w);
    }
}
