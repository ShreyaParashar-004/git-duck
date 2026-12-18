use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs};

use chrono::{DateTime, NaiveDate};
use git_koi::behavior::{Behavior, select_behavior};
use git_koi::coat::KoiBody;
use git_koi::collect::{GhCli, collect_account_snapshot};
use git_koi::history::AccountSnapshot;
use git_koi::koi::{KoiDevelopment, RecentStreak, derive_koi_development};
use git_koi::output::{
    ExportScale, encode_gif_scaled, encode_png_scaled, encode_preview_html_scaled,
};
use git_koi::pond::PondSize;
use git_koi::render::{DuckSwimLoop, render_duck_in};

/// The command's usage, listing the bodies from [`KoiBody::ALL`] so the help names every
/// body the parser accepts, and the pond and scale limits from their definitions.
fn build_usage_text() -> String {
    let body_names = list_body_names();
    format!(
        "Usage: git-koi collect LOGIN [--output FILE]
       git-koi render SNAPSHOT --output-dir DIR [--body BODY] [--size WxH] [--scale N]
       git-koi --help | --version
Collect LOGIN's public GitHub snapshot as JSON through `gh api`: public owned and
contributed repositories, and daily contributions from the account's creation
through yesterday (UTC), the last complete day.
Writes to standard output, or replaces FILE only after collection succeeds.
Requires an authenticated GitHub CLI; in GitHub Actions, set GH_TOKEN to github.token.
Render a collected SNAPSHOT into DIR: koi.gif swims the behavior chosen for its
observation date, koi.png is the still koi, preview.html shows both on light and
dark backgrounds, and koi-line.txt is one line describing the day's koi. BODY is {body_names}.
The pond is {default_pond_size} native pixels unless --size gives another, each side at least
{min_side_pixels} and its area at most {max_area_pixels} pixels, as in {max_side_pixels}x{min_side_pixels}; in a pond that is not
square the koi swims a new track each day, and a longer track makes a longer loop. Each
native pixel becomes N pixels on each side, {default_export_scale} unless --scale gives {min_export_scale} through {max_export_scale}. A
GIF's weight grows with its area and length, and phones may not play a heavy one: for a
wide pond, try --size 768x256 --scale 1.
The options may come in any order. The files are replaced only after all of them are written.
Render prints nothing on success; errors go to stderr and exit 1; invalid usage exits 2.
Examples: git-koi collect octocat --output snapshot.json
          git-koi render snapshot.json --output-dir koi --body asagi
          git-koi render snapshot.json --output-dir koi --size 768x256 --scale 1",
        default_pond_size = PondSize::default(),
        min_side_pixels = PondSize::MIN_SIDE_PIXELS,
        max_side_pixels = PondSize::MAX_SIDE_PIXELS,
        max_area_pixels = PondSize::MAX_AREA_PIXELS,
        default_export_scale = ExportScale::default().pixels_per_native_pixel(),
        min_export_scale = ExportScale::MIN,
        max_export_scale = ExportScale::MAX,
    )
}

/// The body names in [`KoiBody::ALL`]'s order, the default marked and the last joined
/// with "or".
fn list_body_names() -> String {
    let listed_names: Vec<String> = KoiBody::ALL
        .iter()
        .map(|koi_body| {
            if *koi_body == KoiBody::default() {
                format!("{koi_body} (the default)")
            } else {
                koi_body.to_string()
            }
        })
        .collect();
    let (last_name, leading_names) = listed_names
        .split_last()
        .expect("KoiBody::ALL lists at least one body");
    format!("{}, or {last_name}", leading_names.join(", "))
}

fn main() -> ExitCode {
    let program_arguments: Vec<OsString> = env::args_os().skip(1).collect();
    let argument_texts: Vec<Option<&str>> = program_arguments
        .iter()
        .map(|argument| argument.to_str())
        .collect();
    match argument_texts.as_slice() {
        [Some("--help")] | [Some("collect" | "render"), Some("--help")] => {
            println!("{}", build_usage_text());
            ExitCode::SUCCESS
        }
        [Some("--version")] => {
            println!("git-koi {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        [Some("collect"), Some(login)] if !login.starts_with('-') => run_collect(login, None),
        [Some("collect"), Some(login), Some("--output"), _] if !login.starts_with('-') => {
            run_collect(login, Some(Path::new(&program_arguments[3])))
        }
        [Some("render"), Some(snapshot_path), ..] if !snapshot_path.starts_with('-') => {
            match parse_render_options(&program_arguments[2..]) {
                Some(render_options) => run_render(Path::new(snapshot_path), render_options),
                None => exit_with_usage(),
            }
        }
        _ => exit_with_usage(),
    }
}

fn exit_with_usage() -> ExitCode {
    eprintln!("{}", build_usage_text());
    ExitCode::from(2)
}

/// What `render` draws and where, from its options.
struct RenderOptions<'a> {
    output_directory: &'a Path,
    koi_body: KoiBody,
    pond_size: PondSize,
    export_scale: ExportScale,
}

/// Read `render`'s options, each a flag and its value, in any order and at most once;
/// the output directory is required. Anything else is a usage error.
fn parse_render_options(option_arguments: &[OsString]) -> Option<RenderOptions<'_>> {
    let mut output_directory = None;
    let mut koi_body = None;
    let mut pond_size = None;
    let mut export_scale = None;
    let (option_pairs, []) = option_arguments.as_chunks::<2>() else {
        return None;
    };
    for [flag, value] in option_pairs {
        let value_text = value.to_str();
        match flag.to_str()? {
            "--output-dir" if output_directory.is_none() && !value.is_empty() => {
                output_directory = Some(Path::new(value));
            }
            "--body" if koi_body.is_none() => koi_body = Some(value_text?.parse().ok()?),
            "--size" if pond_size.is_none() => pond_size = Some(value_text?.parse().ok()?),
            "--scale" if export_scale.is_none() => export_scale = Some(value_text?.parse().ok()?),
            _ => return None,
        }
    }
    Some(RenderOptions {
        output_directory: output_directory?,
        koi_body: koi_body.unwrap_or_default(),
        pond_size: pond_size.unwrap_or_default(),
        export_scale: export_scale.unwrap_or_default(),
    })
}

fn run_collect(login: &str, output_path: Option<&Path>) -> ExitCode {
    let collection_result = collect_account_snapshot(&GhCli, login, current_utc_date())
        .map_err(|collection_error| collection_error.to_string())
        .and_then(|account_snapshot| {
            serde_json::to_string_pretty(&account_snapshot)
                .map_err(|serialize_error| serialize_error.to_string())
        })
        .and_then(|snapshot_json| write_snapshot(&format!("{snapshot_json}\n"), output_path));
    match collection_result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error_message) => {
            eprintln!("git-koi: {error_message}");
            ExitCode::FAILURE
        }
    }
}

fn run_render(snapshot_path: &Path, render_options: RenderOptions) -> ExitCode {
    let output_directory = render_options.output_directory;
    let render_result = render_day(snapshot_path, &render_options).and_then(|rendered_files| {
        fs::create_dir_all(output_directory)
            .map_err(|create_error| format!("{}: {create_error}", output_directory.display()))?;
        let output_files: Vec<(PathBuf, &[u8])> = rendered_files
            .iter()
            .map(|(file_name, file_bytes)| {
                (output_directory.join(file_name), file_bytes.as_slice())
            })
            .collect();
        replace_files(&output_files)
    });
    match render_result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error_message) => {
            eprintln!("git-koi: {error_message}");
            ExitCode::FAILURE
        }
    }
}

/// Render and encode the day's files in memory, by name, so none is written unless all
/// succeed. The preview's caption names the behavior, observation date, body, and any
/// pond that is not the default.
fn render_day(
    snapshot_path: &Path,
    render_options: &RenderOptions,
) -> Result<[(&'static str, Vec<u8>); 4], String> {
    let RenderOptions {
        koi_body,
        pond_size,
        export_scale,
        ..
    } = *render_options;
    let snapshot_json = fs::read_to_string(snapshot_path)
        .map_err(|read_error| format!("{}: {read_error}", snapshot_path.display()))?;
    let account_snapshot: AccountSnapshot = serde_json::from_str(&snapshot_json)
        .map_err(|parse_error| format!("{}: {parse_error}", snapshot_path.display()))?;
    let koi_development = derive_koi_development(&account_snapshot)
        .map_err(|development_error| development_error.to_string())?;
    let behavior = select_behavior(&koi_development);
    let swim_loop = DuckSwimLoop::new(&koi_development, koi_body, behavior, pond_size);
    let swim_frames =
        (0..swim_loop.frame_count()).map(|frame_index| swim_loop.render_frame(frame_index));
    let gif_bytes = encode_gif_scaled(swim_frames, export_scale)
        .map_err(|encoding_error| encoding_error.to_string())?;
    let png_bytes = encode_png_scaled(
        &render_duck_in(&koi_development, koi_body, pond_size),
        export_scale,
    )
    .map_err(|encoding_error| encoding_error.to_string())?;
    let mut caption = format!(
        "{behavior} for {}, {koi_body} body",
        koi_development.observed_on
    );
    if pond_size != PondSize::default() {
        caption.push_str(&format!(", {pond_size} pond"));
    }
    let preview_html = encode_preview_html_scaled(&caption, pond_size, export_scale)
        .replace("git-koi preview", "git-duck preview")
        .replace("The koi swimming", "The duck swimming")
        .replace("The koi, still", "The duck, still");
    let koi_line = compose_koi_line(behavior, &koi_development);
    Ok([
        ("koi.gif", gif_bytes),
        ("koi.png", png_bytes),
        ("preview.html", preview_html.into_bytes()),
        ("koi-line.txt", format!("{koi_line}\n").into_bytes()),
    ])
}

fn compose_koi_line(behavior: Behavior, koi_development: &KoiDevelopment) -> String {
    let contributions = format_contributions(koi_development.total_contributions);
    let contributions_word = if koi_development.total_contributions == 1 {
        "contribution"
    } else {
        "contributions"
    };
    match &koi_development.streaks.recent {
        Some(RecentStreak::Current(streak_weeks)) => format!(
            "{behavior} today · {}-week streak · {contributions} {contributions_word}",
            streak_weeks.len()
        ),
        _ => format!("{behavior} today · {contributions} {contributions_word}"),
    }
}

/// Format a contribution count with comma thousands separators: 5212 → "5,212".
fn format_contributions(contribution_count: u64) -> String {
    let digits = contribution_count.to_string();
    let mut grouped_digits_reversed = String::with_capacity(digits.len() + digits.len() / 3);
    for (digit_index_from_right, digit) in digits.chars().rev().enumerate() {
        if digit_index_from_right > 0 && digit_index_from_right % 3 == 0 {
            grouped_digits_reversed.push(',');
        }
        grouped_digits_reversed.push(digit);
    }
    grouped_digits_reversed.chars().rev().collect()
}

// GitHub dates its contribution calendar in UTC.
fn current_utc_date() -> NaiveDate {
    let seconds_since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the system clock is after 1970")
        .as_secs();
    DateTime::from_timestamp(
        i64::try_from(seconds_since_epoch).expect("the system clock is in range"),
        0,
    )
    .expect("the system clock is in range")
    .date_naive()
}

/// Write to standard output, or replace the file.
fn write_snapshot(snapshot_json: &str, output_path: Option<&Path>) -> Result<(), String> {
    let Some(output_path) = output_path else {
        return io::stdout()
            .write_all(snapshot_json.as_bytes())
            .map_err(|write_error| format!("standard output: {write_error}"));
    };
    replace_files(&[(output_path.to_path_buf(), snapshot_json.as_bytes())])
}

/// Replace the files through sibling temporary files named after them, writing every
/// file before replacing any, so a failed write replaces nothing and leaves no
/// temporary file. A rename can still fail after every write succeeded; the files
/// renamed before it stay replaced.
fn replace_files(output_files: &[(PathBuf, &[u8])]) -> Result<(), String> {
    let temporary_paths: Vec<PathBuf> = output_files
        .iter()
        .map(|(output_path, _)| {
            let mut temporary_name = output_path.file_name().unwrap_or_default().to_owned();
            temporary_name.push(".tmp");
            output_path.with_file_name(temporary_name)
        })
        .collect();
    for (file_index, (_, file_bytes)) in output_files.iter().enumerate() {
        let temporary_path = &temporary_paths[file_index];
        if let Err(write_error) = fs::write(temporary_path, file_bytes) {
            remove_temporary_files(&temporary_paths[..=file_index]);
            return Err(format!("{}: {write_error}", temporary_path.display()));
        }
    }
    for (file_index, (output_path, _)) in output_files.iter().enumerate() {
        if let Err(rename_error) = fs::rename(&temporary_paths[file_index], output_path) {
            remove_temporary_files(&temporary_paths[file_index..]);
            return Err(format!("{}: {rename_error}", output_path.display()));
        }
    }
    Ok(())
}

/// Remove temporary files left by a failed replacement; one that cannot be removed is
/// left, since the replacement's own error is the one to report.
fn remove_temporary_files(temporary_paths: &[PathBuf]) {
    for temporary_path in temporary_paths {
        let _ = fs::remove_file(temporary_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usage_lists_every_body_the_parser_accepts_and_marks_the_default() {
        let usage_text = build_usage_text();
        let body_sentence = usage_text
            .split_once("BODY is ")
            .and_then(|(_, sentence_onward)| sentence_onward.split_once('.'))
            .map(|(body_sentence, _)| body_sentence)
            .expect("the usage has a sentence listing the bodies");
        for koi_body in KoiBody::ALL {
            assert!(
                body_sentence.contains(&koi_body.to_string()),
                "the usage leaves out {koi_body}: {body_sentence}"
            );
        }
        assert!(
            body_sentence.contains(&format!("{} (the default)", KoiBody::default())),
            "{body_sentence}"
        );
    }

    #[test]
    fn format_contributions_inserts_comma_thousands_separators() {
        assert_eq!(format_contributions(0), "0");
        assert_eq!(format_contributions(999), "999");
        assert_eq!(format_contributions(1_000), "1,000");
        assert_eq!(format_contributions(5_212), "5,212");
        assert_eq!(format_contributions(100_000), "100,000");
        assert_eq!(format_contributions(1_234_567), "1,234,567");
    }
}
