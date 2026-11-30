#![forbid(unsafe_code)]

use std::ffi::CString;
use std::fmt::Display;
use std::path::PathBuf;

use clap::{Arg, ArgAction, Args, Command, CommandFactory, FromArgMatches, Parser, Subcommand};
use serde::Serialize;

use crate::output::ClientError;
use crate::password::ENV_NAME;
use crate::settings_values::{
    Bounds, DEFAULT_COLOR, DEFAULT_OFFSET_X, DEFAULT_OFFSET_Y, DEFAULT_OPACITY, DEFAULT_POSITION,
    DEFAULT_ROTATION, DEFAULT_SIZE_PERCENT, LIMITS, Position,
};

const HELP_TEMPLATE: &str = "{about-with-newline}\n使い方: {usage}\n\n{all-args}{after-help}";

#[derive(Parser)]
#[command(name = "pdf-stamp", about = "PDF に透かしを付け、編集を制限します。")]
struct Arguments {
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
pub(crate) enum Action {
    /// PDF に透かしを付けて保護する
    Apply(Box<Apply>),
    /// 透かしに使うフォントの一覧を表示する
    Fonts(Fonts),
}

#[derive(Args)]
pub(crate) struct Apply {
    /// 入力 PDF のパス（必須）
    #[arg(value_name = "INPUT")]
    input_path: String,
    /// 出力 PDF のパス（必須）。親フォルダは事前に作成してください
    #[arg(short = 'o', long = "output", value_name = "OUTPUT")]
    output_path: String,
    /// 出力の上書きを許可する。省略時は同名の出力があると OUTPUT_EXISTS。入力への上書きは常に不可
    #[arg(long)]
    overwrite: bool,
    #[command(flatten)]
    watermark: Watermark,
    #[arg(
        long,
        allow_hyphen_values = true,
        conflicts_with = "owner_password_file",
        value_name = "PASSWORD",
        help = format!("権限パスワードを直接指定する。プロセス一覧やシェルの履歴に残ることがあります。共用環境では {ENV_NAME} か --owner-password-file を使ってください")
    )]
    pub(crate) owner_password: Option<String>,
    /// 権限パスワードだけを書いた UTF-8 ファイル。末尾の改行を1つ取り除く
    #[arg(long, value_name = "PATH")]
    pub(crate) owner_password_file: Option<PathBuf>,
}

#[derive(Args, Serialize)]
struct Watermark {
    #[arg(long, value_name = "TEXT", help = format!("透かし文字列（必須）。1〜{}文字の1行。空白だけの指定は不可。ハイフンから始まる例は --text=-DRAFT-", LIMITS.text_max_chars))]
    text: String,
    /// フォントの PostScript 名（必須）。pdf-stamp fonts の先頭列から選ぶ
    #[arg(long = "font", value_name = "POSTSCRIPT_NAME")]
    font_postscript_name: String,
    #[arg(long, value_parser = size, value_name = "SIZE", help = format!(
        "透かしの大きさ。{}%〜{}%（整数）か {}pt〜{}pt。単位は必須。省略時は {}%（各ページに収まる最大サイズ）",
        LIMITS.size_percent.min, LIMITS.size_percent.max, LIMITS.size_pt.min, LIMITS.size_pt.max, DEFAULT_SIZE_PERCENT
    ))]
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<Size>,
    #[arg(long, value_name = "#RRGGBB", help = format!(
        "透かしの色。16進数6桁（例 '#FF0000'）。省略時は黒 ({DEFAULT_COLOR})"
    ))]
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    #[arg(
        long = "opacity",
        allow_negative_numbers = true,
        value_name = "PERCENT",
        help = format!("不透明度（{}%、整数）。省略時は {}%", range(LIMITS.opacity_percent), DEFAULT_OPACITY)
    )]
    #[serde(skip_serializing_if = "Option::is_none")]
    opacity_percent: Option<i64>,
    #[arg(long = "rotation", value_parser = finite, allow_negative_numbers = true, value_name = "DEG", help = format!(
        "回転角度（{}度）。反時計回りが正。省略時は {}度",
        range(LIMITS.rotation_deg), DEFAULT_ROTATION
    ))]
    #[serde(skip_serializing_if = "Option::is_none")]
    rotation_deg: Option<f64>,
    #[arg(long, value_name = "POSITION", help = format!(
        "配置位置（下の一覧を参照）。省略時は {}",
        DEFAULT_POSITION.as_str().replace('_', "-")
    ))]
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<String>,
    #[arg(long = "offset-x", value_parser = finite, allow_negative_numbers = true, value_name = "MM", help = format!(
        "横方向のオフセット（{} mm）。右方向が正。省略時は {} mm",
        range(LIMITS.offset_mm), DEFAULT_OFFSET_X
    ))]
    #[serde(skip_serializing_if = "Option::is_none")]
    offset_x_mm: Option<f64>,
    #[arg(long = "offset-y", value_parser = finite, allow_negative_numbers = true, value_name = "MM", help = format!(
        "縦方向のオフセット（{} mm）。上方向が正。省略時は {} mm",
        range(LIMITS.offset_mm), DEFAULT_OFFSET_Y
    ))]
    #[serde(skip_serializing_if = "Option::is_none")]
    offset_y_mm: Option<f64>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
enum Size {
    Percent(i64),
    Pt(f64),
}

#[derive(Args)]
pub(crate) struct Fonts {
    /// 埋め込みできないフォントと、その理由も表示する
    #[arg(long)]
    pub(crate) all: bool,
    /// 全フォントを JSON 形式で出力する。--all の有無にかかわらず利用可否と理由を含む
    #[arg(long)]
    pub(crate) json: bool,
}

#[derive(Serialize)]
struct ProcessRequest {
    input_path: String,
    output_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    overwrite: Option<bool>,
    watermark: Watermark,
    protection: Protection,
}

#[derive(Serialize)]
struct Protection {
    owner_password: String,
}

impl Apply {
    pub(crate) fn request(mut self, owner_password: String) -> Result<CString, ClientError> {
        // A separator from the JSON spelling must not make an invalid CLI spelling valid.
        self.watermark.position = self.watermark.position.map(|value| {
            value
                .chars()
                .map(|character| match character {
                    '-' => '_',
                    '_' => '-',
                    other => other,
                })
                .collect()
        });
        let request = ProcessRequest {
            input_path: self.input_path,
            output_path: self.output_path,
            overwrite: self.overwrite.then_some(true),
            watermark: self.watermark,
            protection: Protection { owner_password },
        };
        serde_json::to_vec(&request)
            .ok()
            .and_then(|json| CString::new(json).ok())
            .ok_or_else(|| {
                ClientError::InvalidArguments("処理要求を JSON に変換できません。".into())
            })
    }
}

fn finite(value: &str) -> Result<f64, &'static str> {
    match value.parse::<f64>() {
        Ok(value) if value.is_finite() => Ok(value),
        _ => Err("有限の数値を指定してください。"),
    }
}

fn size(value: &str) -> Result<Size, &'static str> {
    if let Some(percent) = value.strip_suffix('%') {
        percent
            .parse()
            .map(Size::Percent)
            .map_err(|_| "% の前には整数を指定してください。")
    } else if let Some(points) = value.strip_suffix("pt") {
        finite(points).map(Size::Pt)
    } else {
        Err("大きさの末尾に % または pt を指定してください。")
    }
}

fn range<T: Display>(bounds: Bounds<T>) -> String {
    format!("{}〜{}", bounds.min, bounds.max)
}

pub(crate) fn parse() -> Result<Action, clap::Error> {
    let mut matches = command().try_get_matches()?;
    Arguments::from_arg_matches_mut(&mut matches).map(|arguments| arguments.command)
}

fn command() -> Command {
    let command = japanese_help(Arguments::command())
        .disable_help_subcommand(true)
        .subcommand_help_heading("コマンド")
        .override_usage("pdf-stamp <コマンド> [オプション]\n       pdf-stamp --help\n       pdf-stamp --version")
        .version(env!("CARGO_PKG_VERSION"))
        .arg(Arg::new("version").short('V').long("version")
            .action(ArgAction::Version).help("バージョンを表示する").help_heading("オプション"))
        .mut_subcommand("apply", apply_help)
        .mut_subcommand("fonts", |command| {
            japanese_help(command)
                .override_usage("pdf-stamp fonts [--all] [--json]")
                .after_help("両方を省略すると、埋め込み可能なフォントを表示します。\n列は PostScript 名、フルネーム、ファミリー名、ウェイトの順で、タブ区切りです。")
        });
    let details = ["apply", "fonts"].map(|name| {
        command
            .find_subcommand(name)
            .expect("CLI subcommand")
            .clone()
            .render_help()
            .to_string()
    });
    command.after_help(details.join("\n"))
}

fn apply_help(command: Command) -> Command {
    let positions = Position::ALL.map(|position| position.as_str().replace('_', "-"));
    let password_length = LIMITS.owner_password_max_chars;
    japanese_help(command)
        .override_usage(
            "pdf-stamp apply <INPUT> -o <OUTPUT> --text <TEXT> --font <POSTSCRIPT_NAME> [オプション]",
        )
        .after_help(format!(
            concat!(
                "権限パスワード（必須）\n",
                "  半角英数字・記号・スペースの1〜{password_length}文字を指定します。\n",
                "  --owner-password と --owner-password-file は同時に指定できません。\n",
                "  両方を省略すると環境変数 {env_name} を使います。\n",
                "  いずれも指定しなければ PASSWORD_NOT_SPECIFIED で終了します。\n\n",
                "配置位置の指定値\n  {}\n  {}\n  {}\n\n",
                "使用例\n",
                "  pdf-stamp apply input.pdf -o output.pdf --text \"社外秘\" --font FONT_NAME --owner-password-file password.txt\n",
                "  FONT_NAME は pdf-stamp fonts の先頭列の名前に置き換えます。\n",
                "  オプションの指定例は --size 80%、--rotation -30、--offset-x -0.5 です。",
            ),
            positions[..3].join(", "),
            positions[3..6].join(", "),
            positions[6..].join(", "),
            password_length = password_length,
            env_name = ENV_NAME,
        ))
}

fn japanese_help(command: Command) -> Command {
    command
        .disable_help_flag(true)
        .disable_version_flag(true)
        .help_template(HELP_TEMPLATE)
        .arg(
            Arg::new("help")
                .short('h')
                .long("help")
                .action(ArgAction::Help)
                .help("使い方を表示する"),
        )
        .mut_args(|arg| {
            let heading = if arg.get_id() == "input_path" {
                "引数"
            } else {
                "オプション"
            };
            arg.help_heading(heading)
        })
}
