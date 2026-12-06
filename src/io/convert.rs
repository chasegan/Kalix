//! One conversion path shared by the CLI (`kalix convert`) and the Python
//! API (`kalix.convert`), so the two can never drift (issue #11).
//!
//! It converts between CSV (plain, zip-compressed `.csv.zip` or
//! gzip-compressed `.csv.gz`) and Pixie (`.pxy`). It also reads the old Pixie
//! pair (`.pxt` and `.pxb`), which nothing else in Kalix reads, so that old
//! files can be brought into `.pxy`. (`.res.csv` is read on the IDE side only;
//! the engine has no writer, so it is refused by name rather than silently
//! mistaken for plain CSV.) A future format joins by extending
//! [`TsFileFormat`] and the two match arms in [`convert_ts_file`]; a new CSV
//! compression joins in [`csv_io::csv_compression`] alone.

use std::fs;

use crate::io::csv_io;
use crate::io::oldpixie;
use crate::io::pixie::{self, Codec};
use crate::timeseries::Timeseries;

/// The timeseries file formats the converter speaks, named by extension.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TsFileFormat {
    /// Date-indexed CSV: plain `.csv`, or the same grammar compressed as
    /// `.csv.zip` (one entry per archive, pandas' convention) or `.csv.gz`
    /// (a gzip stream, which has no entries). The compression is read off
    /// the name by [`csv_io::csv_compression`].
    Csv,
    /// A Pixie file (`.pxy`).
    Pixie,
    /// The old Pixie pair (`.pxt` index and `.pxb` values). Either half names
    /// the pair. It can be converted from, but not to.
    OldPixie,
}

/// What a conversion did: the CLI's summary line and the Python return value.
#[derive(Debug)]
pub struct ConvertSummary {
    pub n_series: usize,
    pub n_points: usize,
    /// Every file actually written.
    pub outputs: Vec<String>,
    /// Bytes at the end of a Pixie input that were part of a record and were
    /// left out, or 0. The output holds the whole records only.
    pub incomplete_bytes: u64,
}

impl ConvertSummary {
    /// A sentence saying that the input ended inside a record, or `None` if it did not.
    pub fn incomplete_note(&self, input: &str) -> Option<String> {
        (self.incomplete_bytes > 0).then(|| {
            format!(
                "'{input}' ends inside a record. Its last {} bytes are part of that record and were not converted",
                self.incomplete_bytes
            )
        })
    }
}

/// Names the format of `path` by extension, refusing what the engine cannot
/// honestly convert rather than guessing.
pub fn detect_ts_format(path: &str) -> Result<TsFileFormat, String> {
    // Longest suffix first — the double-extension rule (.res.csv.zip before
    // .csv.zip before .csv), as everywhere else in the codebase.
    let lower = path.to_lowercase();
    if [".res.csv", ".res.csv.zip", ".res.csv.gz"].iter().any(|s| lower.ends_with(s)) {
        Err(format!(
            "'{path}': .res.csv is not supported yet — the engine converts csv, csv.zip, csv.gz and pixie only"
        ))
    } else if lower.ends_with(".csv") || csv_io::csv_compression(path) != csv_io::CsvCompression::None {
        Ok(TsFileFormat::Csv)
    } else if pixie::is_pixie_path(path) {
        Ok(TsFileFormat::Pixie)
    } else if oldpixie::is_old_pixie_path(path) {
        Ok(TsFileFormat::OldPixie)
    } else {
        Err(format!(
            "'{path}': unrecognised timeseries format (expected .csv, .csv.zip, .csv.gz or .pxy)"
        ))
    }
}

/// Suffix for the sibling file a conversion writes before renaming into
/// place. Keeps a failed write from ever destroying an existing output — the
/// original (which may be the input) is only touched by the final rename.
const TMP_SUFFIX: &str = ".kalix_tmp";

/// Converts one timeseries file to another format (or re-encodes within a
/// format). The input is read completely first, and the output is written to
/// a temporary sibling and renamed into place, so converting a file onto
/// itself is safe and a failed write never destroys an existing file.
///
/// `codec` chooses the codec of a Pixie output. `None` takes
/// [`Codec::DEFAULT`]. It is an error with any other output format.
pub fn convert_ts_file(
    input: &str,
    output: &str,
    codec: Option<Codec>,
) -> Result<ConvertSummary, String> {
    let input_format = detect_ts_format(input)?;
    let output_format = detect_ts_format(output)?;
    if output_format == TsFileFormat::OldPixie {
        return Err(oldpixie::write_refusal(output));
    }
    if let (Some(codec), true) = (codec, output_format != TsFileFormat::Pixie) {
        return Err(format!(
            "cannot write '{output}' with codec '{}': a codec applies only to a .pxy output",
            codec.name()
        ));
    }

    let mut incomplete_bytes = 0;
    let series: Vec<Timeseries> = match input_format {
        // read_ts reads the compression off the input name.
        TsFileFormat::Csv => csv_io::read_ts(input).map_err(|e| format!("reading '{input}': {e}"))?,
        // The Pixie reader's messages name the file and the byte.
        TsFileFormat::Pixie => {
            let file = pixie::PixieFile::open(input).map_err(String::from)?;
            incomplete_bytes = file.incomplete_bytes();
            file.read_all().map_err(String::from)?
        }
        TsFileFormat::OldPixie => {
            oldpixie::read_all_series(input).map_err(|e| format!("reading '{input}': {e}"))?
        }
    };
    if series.is_empty() {
        return Err(format!("'{input}' contains no series"));
    }
    let n_series = series.len();
    let n_points = series.iter().map(|s| s.values.len()).sum();
    let refs: Vec<&Timeseries> = series.iter().collect();

    // The temp name's extension says nothing true about the format, so the
    // format, the compression and the zip entry name all come from `output`.
    let tmp = format!("{output}{TMP_SUFFIX}");
    let written = match output_format {
        TsFileFormat::Csv => {
            // CSV shares one time column across every series; a Pixie file can
            // hold series that start and end at different times. Refuse a
            // misaligned set rather than silently stamping every series with
            // the first one's clock.
            let (t0, dt, len) = (series[0].start_timestamp, series[0].step_size, series[0].values.len());
            if let Some(s) = series
                .iter()
                .find(|s| s.start_timestamp != t0 || s.step_size != dt || s.values.len() != len)
            {
                return Err(format!(
                    "cannot write '{output}': CSV shares one time column, but series '{}' \
                     has a different start, timestep or length to '{}'",
                    s.name, series[0].name
                ));
            }
            csv_io::write_ts_opts(&tmp, refs, output).map_err(String::from)
        }
        TsFileFormat::Pixie => pixie::write_file(&tmp, &refs, codec.unwrap_or(Codec::DEFAULT))
            .map_err(String::from),
        TsFileFormat::OldPixie => unreachable!("refused above"),
    };
    written.and_then(|()| fs::rename(&tmp, output).map_err(|e| e.to_string())).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("writing '{output}': {e}")
    })?;

    Ok(ConvertSummary { n_series, n_points, outputs: vec![output.to_string()], incomplete_bytes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use std::fs;
    use std::io::Read;

    /// A per-process scratch path: two `cargo test` invocations racing on one
    /// machine must not share fixture files. Cleaned up by `Scratch::drop`.
    struct Scratch(String);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            Scratch(
                std::env::temp_dir()
                    .join(format!("kalix_convert_{}_{}", std::process::id(), name))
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

    /// A Pixie file that ends inside a record converts as its whole records,
    /// onto itself too, and the summary says what was left out.
    #[test]
    fn a_pixie_input_that_ends_inside_a_record_converts_as_its_whole_records() {
        let csv = Scratch::new("part.csv");
        fs::write(&csv.0, "Date,flow\n2020-01-01,1.5\n2020-01-02,2.75\n").unwrap();
        let pxy = Scratch::new("part.pxy");
        let whole = convert_ts_file(&csv.0, &pxy.0, None).unwrap();
        assert_eq!(whole.incomplete_bytes, 0);
        assert!(whole.incomplete_note(&pxy.0).is_none());

        // A second record that was stopped part-way.
        let mut bytes = fs::read(&pxy.0).unwrap();
        bytes.extend_from_slice(&[1, 9, 0, 0, 0, b'h', b'a']);
        fs::write(&pxy.0, &bytes).unwrap();
        let summary = convert_ts_file(&pxy.0, &pxy.0, None).unwrap();
        assert_eq!((summary.n_series, summary.n_points, summary.incomplete_bytes), (1, 2, 7));
        let note = summary.incomplete_note(&pxy.0).unwrap();
        assert!(note.ends_with("Its last 7 bytes are part of that record and were not converted"), "{note}");
        assert_eq!(pixie::PixieFile::open(&pxy.0).unwrap().incomplete_bytes(), 0);
        assert_eq!(pixie::read_all_series(&pxy.0).unwrap()[0].values, vec![1.5, 2.75]);
    }

    #[test]
    fn csv_to_pixie_and_back_preserves_names_and_values() {
        let src = Scratch::new("src.csv");
        fs::write(
            &src.0,
            "Date,flow,level\n2020-01-01,1.5,10.0\n2020-01-02,2.75,20.0\n",
        )
        .unwrap();

        let pxy = Scratch::new("mid.pxy");
        let summary = convert_ts_file(&src.0, &pxy.0, None).expect("csv -> pixie");
        assert_eq!(summary.n_series, 2);
        assert_eq!(summary.n_points, 4);
        assert_eq!(summary.outputs, vec![pxy.0.clone()]);
        assert!(fs::metadata(format!("{}{TMP_SUFFIX}", pxy.0)).is_err(), "the temporary file is gone");

        let back = Scratch::new("back.csv");
        convert_ts_file(&pxy.0, &back.0, None).expect("pixie -> csv");
        let reread = csv_io::read_ts(&back.0).expect("re-read the round trip");
        assert_eq!(reread.len(), 2);
        assert_eq!(reread[0].name, "flow", "names survive the round trip");
        assert_eq!(reread[1].name, "level");
        assert_eq!(reread[0].values, vec![1.5, 2.75], "values survive exactly");
        assert_eq!(reread[1].values, vec![10.0, 20.0]);
    }

    #[test]
    fn one_row_csv_keeps_its_unknown_timestep_through_pixie() {
        // One row gives no timestep. The Pixie file records 0, not an assumed
        // day, so running the Pixie is refused exactly as running the CSV is.
        let src = Scratch::new("one.csv");
        fs::write(&src.0, "Date,flow\n2020-01-01,1.5\n").unwrap();

        let pxy = Scratch::new("one.pxy");
        let summary = convert_ts_file(&src.0, &pxy.0, None).expect("csv -> pixie");
        assert_eq!(summary.n_points, 1);
        assert_eq!(pixie::PixieFile::open(&pxy.0).unwrap().step_size(), 0);

        let back = Scratch::new("one_back.csv");
        convert_ts_file(&pxy.0, &back.0, None).expect("pixie -> csv");
        let reread = csv_io::read_ts(&back.0).expect("re-read the round trip");
        assert_eq!(reread.len(), 1);
        assert_eq!(reread[0].values, vec![1.5], "the single row survives the round trip");
        assert_eq!(reread[0].step_size, 0, "and still has no timestep");
    }

    #[test]
    fn empty_csv_round_trips_through_pixie_with_a_date_heading() {
        // An empty series has no start, so the heading cannot be decided from it.
        let src = Scratch::new("empty.csv");
        fs::write(&src.0, "Date,flow\n").unwrap();
        let pxy = Scratch::new("empty.pxy");
        convert_ts_file(&src.0, &pxy.0, None).expect("csv -> pixie");
        let back = Scratch::new("empty_back.csv");
        convert_ts_file(&pxy.0, &back.0, None).expect("pixie -> csv");
        assert_eq!(fs::read_to_string(&back.0).unwrap().trim_end(), "date,flow");
    }

    #[test]
    fn pixie_values_survive_at_full_double_precision() {
        // 0.1 is not f32-exact.
        let src = Scratch::new("precise.csv");
        fs::write(&src.0, "Date,x\n2020-01-01,0.1\n2020-01-02,0.2\n").unwrap();
        let pxy = Scratch::new("precise.pxy");
        convert_ts_file(&src.0, &pxy.0, None).expect("csv -> pixie");
        let reread = pixie::read_all_series(&pxy.0).expect("re-read the pixie file");
        assert_eq!(reread[0].values, vec![0.1, 0.2]);
    }

    #[test]
    fn misaligned_pixie_series_are_refused_for_csv() {
        // CSV has one time column; two series with different starts can't
        // share it honestly.
        let mut a = Timeseries::new_daily();
        a.name = "a".to_string();
        a.start_timestamp = crate::tid::utils::wrap_to_u64(1577836800); // 2020-01-01
        a.values = vec![1.0, 2.0];
        let mut b = a.clone();
        b.name = "b".to_string();
        b.start_timestamp = a.start_timestamp + 86400;

        let pxy = Scratch::new("misaligned.pxy");
        pixie::write_file(&pxy.0, &[&a, &b], Codec::DEFAULT).unwrap();

        let out = Scratch::new("misaligned_out.csv");
        let err = convert_ts_file(&pxy.0, &out.0, None).unwrap_err();
        assert!(err.contains("time column"), "{err}");
        assert!(fs::metadata(&out.0).is_err(), "nothing was written");
    }

    #[test]
    fn pixie_series_of_different_lengths_are_refused_for_csv_by_name() {
        let mut a = Timeseries::new_daily();
        a.name = "long".to_string();
        a.start_timestamp = crate::tid::utils::wrap_to_u64(1577836800);
        a.values = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let mut b = a.clone();
        b.name = "short".to_string();
        b.values.truncate(3);

        let pxy = Scratch::new("lengths.pxy");
        pixie::write_file(&pxy.0, &[&a, &b], Codec::DEFAULT).unwrap();
        let out = Scratch::new("lengths_out.csv");
        let err = convert_ts_file(&pxy.0, &out.0, None).unwrap_err();
        assert!(err.contains("time column") && err.contains("'short'") && err.contains("'long'"), "{err}");
        assert!(fs::metadata(&out.0).is_err(), "nothing was written");
    }

    #[test]
    fn a_codec_is_taken_for_a_pixie_output_and_refused_for_any_other() {
        let src = Scratch::new("codec.csv");
        fs::write(&src.0, "Date,q\n2020-01-01,3.5\n2020-01-02,4.5\n2020-01-03,4.5\n").unwrap();
        let pxy = Scratch::new("codec.pxy");

        let codec_of = |path: &str| pixie::PixieFile::open(path).unwrap().series()[0].codec_ids();
        convert_ts_file(&src.0, &pxy.0, None).unwrap();
        assert_eq!(codec_of(&pxy.0), vec![Codec::DEFAULT.id()], "no codec asked for");
        for codec in Codec::ALL {
            // Onto itself: a file is re-encoded in place.
            convert_ts_file(&pxy.0, &pxy.0, Some(codec)).unwrap();
            assert_eq!(codec_of(&pxy.0), vec![codec.id()]);
            assert_eq!(pixie::read_all_series(&pxy.0).unwrap()[0].values, vec![3.5, 4.5, 4.5]);
        }

        let out = Scratch::new("codec_out.csv");
        let err = convert_ts_file(&pxy.0, &out.0, Some(Codec::Px1)).unwrap_err();
        assert!(err.contains("codec 'px1'") && err.contains("only to a .pxy output"), "{err}");
        assert!(fs::metadata(&out.0).is_err(), "nothing was written");
    }

    const OLD: &str = "./src/tests/example_data/oldpixie";

    #[test]
    fn an_old_pixie_pair_converts_to_pixie_and_to_csv() {
        let expected = oldpixie::read_all_series(&format!("{OLD}/doubles.pxt")).unwrap();
        // Either half names the pair.
        for half in ["doubles.pxt", "doubles.pxb"] {
            let pxy = Scratch::new("from_old.pxy");
            let summary = convert_ts_file(&format!("{OLD}/{half}"), &pxy.0, None).expect("old -> pixie");
            assert_eq!((summary.n_series, summary.n_points), (3, 600));
            let read = pixie::read_all_series(&pxy.0).unwrap();
            for (new, old) in read.iter().zip(&expected) {
                assert_eq!((&new.name, new.step_size, new.start_timestamp), (&old.name, old.step_size, old.start_timestamp));
                assert!(new.values.iter().zip(&old.values).all(|(a, b)| a.to_bits() == b.to_bits()));
                assert_eq!(new.values.len(), old.values.len());
            }
        }
        let csv = Scratch::new("from_old.csv");
        convert_ts_file(&format!("{OLD}/floats.pxt"), &csv.0, None).expect("old -> csv");
        assert_eq!(csv_io::read_ts(&csv.0).unwrap()[0].values.len(), 100);
    }

    #[test]
    fn an_old_pair_on_two_steps_is_refused_for_pixie_by_series_name() {
        let pxy = Scratch::new("mixed.pxy");
        let err = convert_ts_file(&format!("{OLD}/mixed_steps.pxt"), &pxy.0, None).unwrap_err();
        assert!(err.contains("one step size") && err.contains("'hourly'") && err.contains("'daily'"), "{err}");
        assert!(err.contains(&format!("writing '{}'", pxy.0)) && !err.contains(TMP_SUFFIX), "{err}");
        assert!(fs::metadata(&pxy.0).is_err(), "nothing was written");
        assert!(fs::metadata(format!("{}{TMP_SUFFIX}", pxy.0)).is_err(), "nor left behind");
    }

    #[test]
    fn the_old_pixie_pair_is_never_written() {
        let src = Scratch::new("to_old.csv");
        fs::write(&src.0, "Date,q\n2020-01-01,3.5\n2020-01-02,4.5\n").unwrap();
        for name in ["out.pxt", "out.pxb"] {
            let out = Scratch::new(name);
            let err = convert_ts_file(&src.0, &out.0, None).unwrap_err();
            assert!(err.contains("no longer writes") && err.contains(".pxy"), "{err}");
            assert!(fs::metadata(&out.0).is_err(), "nothing was written");
        }
    }

    #[test]
    fn converting_a_file_onto_itself_is_safe() {
        let src = Scratch::new("inplace.csv");
        fs::write(&src.0, "Date,q\n2020-01-01,3.5\n2020-01-02,4.5\n").unwrap();

        convert_ts_file(&src.0, &src.0, None).expect("csv -> same csv");
        let reread = csv_io::read_ts(&src.0).expect("re-read after in-place re-encode");
        assert_eq!(reread[0].values, vec![3.5, 4.5]);
    }

    #[test]
    fn csv_zip_round_trips_and_decompresses_to_the_plain_csv_bytes() {
        let content = "Date,flow,level\n2020-01-01,1.5,10.0\n2020-01-02,2.75,20.0\n";
        let src = Scratch::new("zip_src.csv");
        fs::write(&src.0, content).unwrap();

        // The cross-platform pin (issue #409): a .csv.zip's single entry must
        // decompress to exactly the bytes the plain CSV writer would produce,
        // under the entry name pandas expects (archive name minus .zip).
        let plain = Scratch::new("zip_plain.csv");
        let zipped = Scratch::new("zip_out.csv.zip");
        convert_ts_file(&src.0, &plain.0, None).expect("csv -> csv");
        convert_ts_file(&src.0, &zipped.0, None).expect("csv -> csv.zip");

        let mut archive = zip::ZipArchive::new(fs::File::open(&zipped.0).unwrap())
            .expect("output is a valid zip archive");
        assert_eq!(archive.len(), 1, "exactly one entry");
        let mut entry = archive.by_index(0).unwrap();
        assert_eq!(entry.name().unwrap(), csv_io::zip_inner_name(&zipped.0),
            "the entry is named from the real archive name minus .zip (pandas' \
             convention), never from the temp staging name");
        let mut decompressed = Vec::new();
        entry.read_to_end(&mut decompressed).unwrap();
        assert_eq!(decompressed, fs::read(&plain.0).unwrap(),
            "decompressed bytes must equal the plain CSV writer's output");
        drop(entry);
        drop(archive);

        // And the data survives the full round trip.
        let back = Scratch::new("zip_back.csv");
        convert_ts_file(&zipped.0, &back.0, None).expect("csv.zip -> csv");
        let reread = csv_io::read_ts(&back.0).unwrap();
        assert_eq!(reread[0].name, "flow");
        assert_eq!(reread[0].values, vec![1.5, 2.75]);
        assert_eq!(reread[1].values, vec![10.0, 20.0]);
    }

    #[test]
    fn csv_zip_output_is_byte_reproducible() {
        // The entry timestamp is pinned to the DOS epoch, so identical
        // content zips to identical bytes — rewriting a result must not churn
        // the file. (Within one build only: a zip/flate2 upgrade may
        // legitimately change the encoding; the cross-version contract is
        // decompressed content, not bytes.)
        // Same TARGET both times: the entry name derives from the archive
        // name, so archives at different paths legitimately differ by it.
        let src = Scratch::new("repro.csv");
        fs::write(&src.0, "Date,q\n2020-01-01,1.0\n2020-01-02,2.0\n").unwrap();
        let out = Scratch::new("repro.csv.zip");
        convert_ts_file(&src.0, &out.0, None).unwrap();
        let first = fs::read(&out.0).unwrap();
        convert_ts_file(&src.0, &out.0, None).unwrap();
        assert_eq!(first, fs::read(&out.0).unwrap());
    }

    #[test]
    fn multi_entry_zip_is_refused_like_pandas() {
        // Pandas parity: a .csv.zip holds exactly one file; reading "the
        // first of several" would silently guess which one the data is.
        use std::io::Write;
        let multi = Scratch::new("multi.csv.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&multi.0).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, body) in [("a.csv", "Date,q\n2020-01-01,1.0\n"), ("b.csv", "Date,q\n2020-01-01,2.0\n")] {
            writer.start_file(name, options).unwrap();
            writer.write_all(body.as_bytes()).unwrap();
        }
        writer.finish().unwrap();

        let err = csv_io::read_ts(&multi.0).err().expect("a two-entry archive must refuse");
        assert!(format!("{err}").contains("exactly one file"), "{err}");
    }

    #[test]
    fn res_csv_zip_is_refused_like_res_csv() {
        let err = convert_ts_file("results.res.csv.zip", "out.csv", None).unwrap_err();
        assert!(err.contains(".res.csv is not supported"), "{err}");
    }

    #[test]
    fn csv_gz_round_trips_and_decompresses_to_the_plain_csv_bytes() {
        // The cross-platform pin: a .csv.gz decompresses to
        // exactly the bytes the plain CSV writer would produce.
        let content = "Date,flow,level\n2020-01-01,1.5,10.0\n2020-01-02,2.75,20.0\n";
        let src = Scratch::new("gz_src.csv");
        fs::write(&src.0, content).unwrap();
        let plain = Scratch::new("gz_plain.csv");
        let gzipped = Scratch::new("gz_out.csv.gz");
        convert_ts_file(&src.0, &plain.0, None).expect("csv -> csv");
        convert_ts_file(&src.0, &gzipped.0, None).expect("csv -> csv.gz");

        let mut decompressed = Vec::new();
        GzDecoder::new(fs::File::open(&gzipped.0).unwrap())
            .read_to_end(&mut decompressed)
            .expect("output is valid gzip");
        assert_eq!(decompressed, fs::read(&plain.0).unwrap(),
            "decompressed bytes must equal the plain CSV writer's output");

        let back = Scratch::new("gz_back.csv");
        convert_ts_file(&gzipped.0, &back.0, None).expect("csv.gz -> csv");
        let reread = csv_io::read_ts(&back.0).unwrap();
        assert_eq!(reread[0].name, "flow");
        assert_eq!(reread[0].values, vec![1.5, 2.75]);
        assert_eq!(reread[1].values, vec![10.0, 20.0]);
    }

    #[test]
    fn csv_gz_output_is_byte_reproducible() {
        // MTIME is pinned to 0, so identical content gzips to identical bytes
        // (within one build; the cross-version contract is decompressed content).
        let src = Scratch::new("gz_repro.csv");
        fs::write(&src.0, "Date,q\n2020-01-01,1.0\n2020-01-02,2.0\n").unwrap();
        let out = Scratch::new("gz_repro.csv.gz");
        convert_ts_file(&src.0, &out.0, None).unwrap();
        let first = fs::read(&out.0).unwrap();
        convert_ts_file(&src.0, &out.0, None).unwrap();
        assert_eq!(first, fs::read(&out.0).unwrap());
    }

    #[test]
    fn res_csv_gz_is_refused_like_res_csv() {
        let err = convert_ts_file("results.res.csv.gz", "out.csv", None).unwrap_err();
        assert!(err.contains(".res.csv is not supported"), "{err}");
    }

    #[test]
    fn a_plain_gz_is_not_taken_for_csv() {
        let err = convert_ts_file("data.gz", "out.csv", None).unwrap_err();
        assert!(err.contains("unrecognised"), "{err}");
    }

    #[test]
    fn unknown_extensions_are_refused_by_name() {
        let err = convert_ts_file("data.parquet", "out.csv", None).unwrap_err();
        assert!(err.contains("unrecognised"), "{err}");
        let err = convert_ts_file("in.csv", "out.xlsx", None).unwrap_err();
        assert!(err.contains("unrecognised"), "{err}");
    }

    #[test]
    fn res_csv_is_refused_honestly_not_mistaken_for_plain_csv() {
        let err = convert_ts_file("results.res.csv", "out.pxy", None).unwrap_err();
        assert!(err.contains(".res.csv"), "{err}");
    }
}
