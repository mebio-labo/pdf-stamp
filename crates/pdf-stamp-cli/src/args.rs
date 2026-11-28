#![forbid(unsafe_code)]

use std::ffi::CString;
use std::path::PathBuf;

use clap::{Arg, ArgAction, Args, Command, CommandFactory, FromArgMatches, Parser, Subcommand};
use serde::Serialize;

use crate::output::ClientError;

const HELP_TEMPLATE: &str = "{about-with-newline}\n使い方: {usage}\n\n{all-args}";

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
    /// 入力 PDF のパス
    #[arg(value_name = "INPUT")]
    input_path: String,
    /// 出力 PDF のパス
    #[arg(short = 'o', long = "output", value_name = "OUTPUT")]
    output_path: String,
    /// 既にある出力ファイルの置き換えを許可する
    #[arg(long)]
    overwrite: bool,
    #[command(flatten)]
    watermark: Watermark,
    /// 権限パスワード。プロセス一覧やシェルの履歴に残ることがあります。共用環境では PDF_STAMP_OWNER_PASSWORD か --owner-password-file を使ってください。
    #[arg(
        long,
        allow_hyphen_values = true,
        conflicts_with = "owner_password_file",
        value_name = "PASSWORD"
    )]
    pub(crate) owner_password: Option<String>,
    /// 権限パスワードを読み込む UTF-8 ファイル
    #[arg(long, value_name = "PATH")]
    pub(crate) owner_password_file: Option<PathBuf>,
}

#[derive(Args, Serialize)]
struct Watermark {
    /// 透かしにする文字列
    #[arg(long, value_name = "TEXT")]
    text: String,
    /// フォントの PostScript 名
    #[arg(long = "font", value_name = "POSTSCRIPT_NAME")]
    font_postscript_name: String,
    /// 文字サイズ。割合は 80%、ポイントは 48pt のように指定する
    #[arg(long, value_parser = size, value_name = "SIZE")]
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<Size>,
    /// 透かしの色
    #[arg(long, value_name = "#RRGGBB")]
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    /// 不透明度（%）
    #[arg(
        long = "opacity",
        allow_negative_numbers = true,
        value_name = "PERCENT"
    )]
    #[serde(skip_serializing_if = "Option::is_none")]
    opacity_percent: Option<i64>,
    /// 回転角度（度）。反時計回りが正
    #[arg(long = "rotation", value_parser = finite, allow_negative_numbers = true, value_name = "DEG")]
    #[serde(skip_serializing_if = "Option::is_none")]
    rotation_deg: Option<f64>,
    /// 配置位置。top-left、center、bottom-right など
    #[arg(long, value_name = "POSITION")]
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<String>,
    /// 横方向のオフセット（mm）。右方向が正
    #[arg(long = "offset-x", value_parser = finite, allow_negative_numbers = true, value_name = "MM")]
    #[serde(skip_serializing_if = "Option::is_none")]
    offset_x_mm: Option<f64>,
    /// 縦方向のオフセット（mm）。上方向が正
    #[arg(long = "offset-y", value_parser = finite, allow_negative_numbers = true, value_name = "MM")]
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
    /// 全フォントを JSON 形式で出力する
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

pub(crate) fn parse() -> Result<Action, clap::Error> {
    let mut matches = command().try_get_matches()?;
    Arguments::from_arg_matches_mut(&mut matches).map(|arguments| arguments.command)
}

fn command() -> Command {
    japanese_help(Arguments::command())
        .disable_help_subcommand(true)
        .subcommand_help_heading("コマンド")
        .override_usage("pdf-stamp <コマンド> [オプション]\n       pdf-stamp --help\n       pdf-stamp --version")
        .version(env!("CARGO_PKG_VERSION"))
        .arg(Arg::new("version").short('V').long("version")
            .action(ArgAction::Version).help("バージョンを表示する").help_heading("オプション"))
        .mut_subcommand("apply", |command| japanese_help(command).override_usage(
            "pdf-stamp apply <INPUT> -o <OUTPUT> --text <TEXT> --font <POSTSCRIPT_NAME> [オプション]"))
        .mut_subcommand("fonts", |command| japanese_help(command).override_usage("pdf-stamp fonts [--all] [--json]"))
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
