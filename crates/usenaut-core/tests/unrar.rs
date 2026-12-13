//! Acceptance tests for HTF-04, the RAR store-mode extractor, over the committed fixtures in
//! `tests/fixtures/rar/` (made once by `make.sh` with real `rar`).

use std::error::Error;
use std::path::{Path, PathBuf};

use usenaut_core::unrar::{Inner, UnpackError, extract, inspect};

type TestResult = Result<(), Box<dyn Error>>;

const PAYLOAD_LEN: u64 = 262_144;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/rar")
        .join(name)
}

fn payload() -> Vec<u8> {
    (0..PAYLOAD_LEN).map(|i| (i % 251) as u8).collect()
}

fn rar4() -> Vec<PathBuf> {
    ["set4.rar", "set4.r00", "set4.r01"].map(fixture).to_vec()
}

fn rar5() -> Vec<PathBuf> {
    [
        "tryit.rar.movie.part1.rar",
        "tryit.rar.movie.part2.rar",
        "tryit.rar.movie.part3.rar",
    ]
    .map(fixture)
    .to_vec()
}

fn movie() -> Inner {
    Inner {
        name: "movie.mkv".to_owned(),
        size: PAYLOAD_LEN,
    }
}

/// Extract `volumes` into a fresh directory; the result and the bytes written (if any).
/// The outcome of an extract and the bytes it wrote.
type Extracted = (Result<Inner, UnpackError>, Vec<u8>);

fn extracted(volumes: &[PathBuf]) -> Result<Extracted, Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("out.bin");
    let got = extract(volumes, &out);
    let bytes = std::fs::read(&out).unwrap_or_default();
    Ok((got, bytes))
}

/// Copies of `volumes` in a temp dir, so one can be damaged.
fn copies(volumes: &[PathBuf]) -> Result<(tempfile::TempDir, Vec<PathBuf>), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let mut out = Vec::new();
    for v in volumes {
        let to = dir.path().join(v.file_name().ok_or("name")?);
        std::fs::copy(v, &to)?;
        out.push(to);
    }
    Ok((dir, out))
}

#[test]
fn a_rar4_multi_volume_set_extracts_to_the_payload() -> TestResult {
    let (got, bytes) = extracted(&rar4())?;
    assert_eq!(got, Ok(movie()));
    assert_eq!(bytes, payload());
    Ok(())
}

#[test]
fn a_rar5_multi_volume_set_extracts_to_the_payload() -> TestResult {
    let (got, bytes) = extracted(&rar5())?;
    assert_eq!(got, Ok(movie()));
    assert_eq!(bytes, payload());
    Ok(())
}

#[test]
fn a_single_volume_rar5_extracts_to_the_payload() -> TestResult {
    let (got, bytes) = extracted(&[fixture("single5.rar")])?;
    assert_eq!(got, Ok(movie()));
    assert_eq!(bytes, payload());
    Ok(())
}

#[test]
fn inspect_names_the_file_and_its_size_from_the_first_volume_alone() {
    assert_eq!(inspect(&fixture("set4.rar")), Ok(movie()));
    assert_eq!(inspect(&fixture("tryit.rar.movie.part1.rar")), Ok(movie()));
    assert_eq!(inspect(&fixture("single5.rar")), Ok(movie()));
}

#[test]
fn a_compressed_set_is_refused_as_compressed() {
    let first = fixture("comp5.part1.rar");
    assert_eq!(inspect(&first), Err(UnpackError::Compressed));
    let all: Vec<PathBuf> = (1..=3)
        .map(|n| fixture(&format!("comp5.part{n}.rar")))
        .collect();
    let dir = tempfile::tempdir();
    assert!(dir.is_ok());
    if let Ok(dir) = dir {
        assert_eq!(
            extract(&all, &dir.path().join("o")),
            Err(UnpackError::Compressed)
        );
    }
}

#[test]
fn an_encrypted_set_is_refused_as_encrypted() {
    for name in ["enc5.rar", "enc4.rar", "encfile5.rar"] {
        assert_eq!(
            inspect(&fixture(name)),
            Err(UnpackError::Encrypted),
            "{name}"
        );
    }
}

#[test]
fn a_set_of_two_files_is_refused_with_the_count() -> TestResult {
    assert_eq!(
        inspect(&fixture("two5.rar")),
        Err(UnpackError::MultipleFiles(2))
    );
    let (got, _) = extracted(&[fixture("two5.rar")])?;
    assert_eq!(got, Err(UnpackError::MultipleFiles(2)));
    Ok(())
}

#[test]
fn dropping_the_middle_volume_is_a_missing_volume_not_a_crc_mismatch() -> TestResult {
    for set in [rar4(), rar5()] {
        let without = vec![set[0].clone(), set[2].clone()];
        let (got, _) = extracted(&without)?;
        assert!(
            matches!(got, Err(UnpackError::MissingVolume(_))),
            "{without:?}: {got:?}"
        );
    }
    Ok(())
}

#[test]
fn volumes_out_of_order_or_short_are_a_missing_volume() -> TestResult {
    for set in [rar4(), rar5()] {
        let swapped = vec![set[0].clone(), set[2].clone(), set[1].clone()];
        let (got, _) = extracted(&swapped)?;
        assert!(matches!(got, Err(UnpackError::MissingVolume(_))), "{got:?}");
        let (got, _) = extracted(&set[..2])?;
        assert!(matches!(got, Err(UnpackError::MissingVolume(_))), "{got:?}");
    }
    Ok(())
}

#[test]
fn one_flipped_stored_byte_is_a_crc_mismatch_and_leaves_no_output() -> TestResult {
    for set in [rar4(), rar5()] {
        let (dir, volumes) = copies(&set)?;
        let mut second = std::fs::read(&volumes[1])?;
        // Well inside the stored data of the middle volume, past its headers.
        second[50_000] ^= 0x01;
        std::fs::write(&volumes[1], second)?;
        let out = dir.path().join("out.bin");
        assert_eq!(extract(&volumes, &out), Err(UnpackError::CrcMismatch));
        assert!(!Path::new(&out).exists(), "a bad file is not left behind");
    }
    Ok(())
}

#[test]
fn errors_read_as_the_interface_says() {
    assert_eq!(UnpackError::Compressed.to_string(), "compressed");
    assert_eq!(UnpackError::Encrypted.to_string(), "encrypted");
    assert_eq!(UnpackError::MultipleFiles(2).to_string(), "2 files inside");
    assert_eq!(
        UnpackError::MissingVolume(1).to_string(),
        "volume 1 missing"
    );
    assert_eq!(UnpackError::CrcMismatch.to_string(), "CRC mismatch");
    assert_eq!(
        UnpackError::Unrecognised("x".to_owned()).to_string(),
        "unrecognised: x"
    );
}

#[test]
fn something_that_is_not_a_rar_is_unrecognised() -> TestResult {
    let dir = tempfile::tempdir()?;
    let junk = dir.path().join("junk.rar");
    std::fs::write(&junk, b"this is not a rar volume at all")?;
    assert!(matches!(inspect(&junk), Err(UnpackError::Unrecognised(_))));
    assert!(matches!(
        inspect(&dir.path().join("absent.rar")),
        Err(UnpackError::Unrecognised(_))
    ));
    Ok(())
}

#[test]
fn a_compressed_rar4_is_refused_as_compressed() {
    assert_eq!(inspect(&fixture("comp4.rar")), Err(UnpackError::Compressed));
}

#[test]
fn extract_refuses_encrypted_sets_before_anything_else() -> TestResult {
    for name in ["enc5.rar", "enc4.rar", "encfile5.rar"] {
        let (got, bytes) = extracted(&[fixture(name)])?;
        assert_eq!(got, Err(UnpackError::Encrypted), "{name}");
        assert!(bytes.is_empty());
    }
    Ok(())
}

#[test]
fn a_volume_that_is_not_the_continuation_expected_is_a_missing_volume() -> TestResult {
    for set in [rar4(), rar5()] {
        // The middle volume first: it is the middle of a file, not its start.
        let (got, _) = extracted(&[set[1].clone(), set[0].clone(), set[2].clone()])?;
        assert_eq!(got, Err(UnpackError::MissingVolume(0)));
        // The first volume dropped: the set starts with the middle of a file.
        let (got, _) = extracted(&set[1..])?;
        assert_eq!(got, Err(UnpackError::MissingVolume(0)));
    }
    Ok(())
}

fn many(names: [&str; 5]) -> Vec<PathBuf> {
    names.map(fixture).to_vec()
}

fn many4() -> Vec<PathBuf> {
    many([
        "many4.rar",
        "many4.r00",
        "many4.r01",
        "many4.r02",
        "many4.r03",
    ])
}

fn many5() -> Vec<PathBuf> {
    many([
        "many5.part1.rar",
        "many5.part2.rar",
        "many5.part3.rar",
        "many5.part4.rar",
        "many5.part5.rar",
    ])
}

#[test]
fn a_five_volume_set_of_either_kind_extracts() -> TestResult {
    for set in [many4(), many5()] {
        let (got, bytes) = extracted(&set)?;
        assert_eq!(
            got,
            Ok(Inner {
                name: "movie.mkv".to_owned(),
                size: 8192
            })
        );
        assert_eq!(bytes, payload()[..8192]);
    }
    Ok(())
}

#[test]
fn swapped_middle_volumes_are_a_missing_volume_even_when_their_sizes_add_up() -> TestResult {
    // Every middle volume is the same size, so the sizes alone would pass and only the CRC
    // would fail: the volumes' own numbers say which one is out of place.
    for set in [many4(), many5()] {
        let swapped = vec![
            set[0].clone(),
            set[2].clone(),
            set[1].clone(),
            set[3].clone(),
            set[4].clone(),
        ];
        let (got, _) = extracted(&swapped)?;
        assert_eq!(got, Err(UnpackError::MissingVolume(1)), "{swapped:?}");
    }
    Ok(())
}

#[test]
fn the_committed_rar4_set_reordered_names_the_first_volume_out_of_place() -> TestResult {
    let set = rar4();
    let (got, _) = extracted(&[set[0].clone(), set[2].clone(), set[1].clone()])?;
    assert_eq!(got, Err(UnpackError::MissingVolume(1)));
    let (got, _) = extracted(&[set[2].clone(), set[1].clone(), set[0].clone()])?;
    assert_eq!(got, Err(UnpackError::MissingVolume(0)));
    Ok(())
}

#[test]
fn inspect_of_a_middle_volume_says_the_first_is_missing() {
    assert_eq!(
        inspect(&fixture("set4.r00")),
        Err(UnpackError::MissingVolume(0))
    );
    assert_eq!(
        inspect(&fixture("tryit.rar.movie.part2.rar")),
        Err(UnpackError::MissingVolume(0))
    );
}

#[test]
fn a_header_with_a_wrong_checksum_is_refused_and_nothing_is_saved() -> TestResult {
    // The first header's own CRC field: nothing else in the volume changes.
    for (set, at) in [(rar4(), 7_usize), (rar5(), 8)] {
        let (dir, volumes) = copies(&set)?;
        let mut first = std::fs::read(&volumes[0])?;
        first[at] ^= 0x01;
        std::fs::write(&volumes[0], first)?;
        let out = dir.path().join("out.bin");
        match extract(&volumes, &out) {
            Err(UnpackError::Unrecognised(why)) => assert!(why.contains("CRC"), "{why}"),
            other => return Err(format!("expected a header refusal, got {other:?}").into()),
        }
        assert!(!out.exists());
        assert!(matches!(
            inspect(&volumes[0]),
            Err(UnpackError::Unrecognised(_))
        ));
    }
    Ok(())
}
