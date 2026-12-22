use aether_core::{
    AspectRatio, EqualizerPreset, PlaybackSnapshot, PlaylistItem, RepeatMode, TrackKind,
    VideoAdjustments,
};
use aether_core::storage::HistoryEntry;
use iced::widget::{
    button, column, container, row, scrollable, slider, text, text_input, Space,
};
use iced::{Alignment, Element, Length};

use crate::app::Message;
use crate::theme::LiquidGlassPalette;

pub const EQ_LABELS: [&str; 10] = [
    "31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
];

pub fn eq_preset_gains(preset: EqualizerPreset) -> (f32, [f32; 10]) {
    match preset {
        EqualizerPreset::Flat => (0.0, [0.0; 10]),
        EqualizerPreset::Cinema => (1.5, [4.0, 3.0, 1.5, 0.0, -0.5, 0.5, 2.0, 2.5, 3.0, 2.0]),
        EqualizerPreset::VocalBoost => {
            (1.0, [-2.5, -1.5, 0.0, 2.5, 4.5, 4.5, 3.0, 1.0, -0.5, -1.5])
        }
        EqualizerPreset::Bass => (0.5, [6.0, 5.0, 3.5, 1.5, 0.0, -0.5, 0.0, 0.5, 1.0, 1.0]),
        EqualizerPreset::LateNight => {
            (2.0, [-3.0, -2.0, 0.0, 2.0, 3.5, 3.5, 2.0, 0.5, -1.5, -2.5])
        }
        EqualizerPreset::Custom => (0.0, [0.0; 10]),
    }
}

pub fn format_time(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Floating Nerd Stats HUD (`I` shortcut).
pub fn view_stats_overlay<'a>(
    snapshot: &'a PlaybackSnapshot,
    palette: LiquidGlassPalette,
) -> Element<'a, Message> {
    let s = &snapshot.stats;
    let hwdec = if s.hwdec_current.is_empty() {
        "software"
    } else {
        s.hwdec_current.as_str()
    };
    let vcodec = if s.video_codec.is_empty() {
        "—"
    } else {
        s.video_codec.as_str()
    };
    let acodec = if s.audio_codec.is_empty() {
        "—"
    } else {
        s.audio_codec.as_str()
    };

    container(
        column![
            row![
                text("Codec & Performance").size(14).color(palette.text_primary),
                Space::with_width(Length::Fill),
                button(text("x").size(12))
                    .padding([2, 7])
                    .style(move |_, st| palette.glass_button_style(st, false))
                    .on_press(Message::ToggleStats),
            ]
            .align_y(Alignment::Center),
            text(format!("Resolution: {}x{}", s.width, s.height))
                .size(12)
                .color(palette.text_secondary),
            text(format!(
                "FPS: {:.2}  |  Dropped: {}",
                s.fps, s.dropped_frames
            ))
            .size(12)
            .color(palette.text_secondary),
            text(format!("Video: {vcodec} ({} kbps)", s.video_bitrate_kbps))
                .size(12)
                .color(palette.text_secondary),
            text(format!("Audio: {acodec} ({} kbps)", s.audio_bitrate_kbps))
                .size(12)
                .color(palette.text_secondary),
            text(format!("HWDec: {hwdec}  |  A/V Sync: {:+.1} ms", s.av_sync_ms))
                .size(12)
                .color(palette.accent),
        ]
        .spacing(5),
    )
    .width(Length::Fixed(310.0))
    .padding(14)
    .style(move |_| palette.glass_panel_style(16.0, 0.92))
    .into()
}

/// Collapsible Glass Playlist Drawer (right side).
pub fn view_playlist_drawer<'a>(
    items: &'a [PlaylistItem],
    current_index: Option<usize>,
    filter: &'a str,
    shuffle: bool,
    repeat: RepeatMode,
    palette: LiquidGlassPalette,
) -> Element<'a, Message> {
    let repeat_label = match repeat {
        RepeatMode::Off => "Repeat: Off",
        RepeatMode::One => "Repeat: One",
        RepeatMode::All => "Repeat: All",
    };

    let query = filter.to_lowercase();
    let mut list_col = column![].spacing(6);
    for (idx, item) in items.iter().enumerate() {
        if !query.is_empty() && !item.title.to_lowercase().contains(&query) {
            continue;
        }
        let is_active = current_index == Some(idx);
        let label = if is_active {
            format!("▶ {}", item.title)
        } else {
            item.title.clone()
        };
        list_col = list_col.push(
            row![
                button(text(label).size(13).color(palette.text_primary))
                    .width(Length::Fill)
                    .padding([8, 10])
                    .style(move |_, st| palette.glass_button_style(st, is_active))
                    .on_press(Message::PlayPlaylistIndex(idx)),
                button(text("x").size(11))
                    .padding([6, 8])
                    .style(move |_, st| palette.glass_button_style(st, false))
                    .on_press(Message::RemovePlaylistIndex(idx)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }

    if items.is_empty() {
        list_col = list_col.push(
            text("Playlist is empty.\nDrop files or click + Add.")
                .size(12)
                .color(palette.text_secondary),
        );
    }

    container(
        column![
            row![
                text("Playlist").size(16).color(palette.text_primary),
                Space::with_width(Length::Fill),
                button(text("+ Add").size(12))
                    .padding([4, 10])
                    .style(move |_, st| palette.glass_button_style(st, false))
                    .on_press(Message::OpenFileDialog),
                button(text("M3U").size(12))
                    .padding([4, 8])
                    .style(move |_, st| palette.glass_button_style(st, false))
                    .on_press(Message::ExportPlaylistM3u),
                button(text("x").size(12))
                    .padding([4, 8])
                    .style(move |_, st| palette.glass_button_style(st, false))
                    .on_press(Message::TogglePlaylist),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            text_input("Filter playlist...", filter)
                .on_input(Message::PlaylistFilterChanged)
                .padding(8)
                .size(13),
            row![
                button(text(if shuffle { "Shuffle: On" } else { "Shuffle: Off" }).size(12))
                    .padding([5, 10])
                    .style(move |_, st| palette.glass_button_style(st, shuffle))
                    .on_press(Message::ToggleShuffle),
                button(text(repeat_label).size(12))
                    .padding([5, 10])
                    .style(move |_, st| palette.glass_button_style(st, repeat != RepeatMode::Off))
                    .on_press(Message::CycleRepeatMode),
            ]
            .spacing(8),
            scrollable(list_col).height(Length::Fill),
        ]
        .spacing(10),
    )
    .width(Length::Fixed(320.0))
    .height(Length::Fill)
    .padding(16)
    .style(move |_| palette.glass_panel_style(18.0, 0.94))
    .into()
}

/// 10-band Graphic Equalizer floating Liquid Glass popover.
pub fn view_equalizer_popover<'a>(
    preset: EqualizerPreset,
    preamp_db: f32,
    gains: &'a [f32; 10],
    palette: LiquidGlassPalette,
) -> Element<'a, Message> {
    let presets = [
        ("Flat", EqualizerPreset::Flat),
        ("Cinema", EqualizerPreset::Cinema),
        ("Vocal", EqualizerPreset::VocalBoost),
        ("Bass", EqualizerPreset::Bass),
        ("Late Night", EqualizerPreset::LateNight),
    ];

    let mut preset_row = row![].spacing(6);
    for (label, p) in presets {
        let active = preset == p;
        preset_row = preset_row.push(
            button(text(label).size(12))
                .padding([5, 10])
                .style(move |_, st| palette.glass_button_style(st, active))
                .on_press(Message::SelectEqPreset(p)),
        );
    }

    let mut bands_col = column![].spacing(6);
    for (idx, label) in EQ_LABELS.iter().enumerate() {
        let gain = gains[idx];
        bands_col = bands_col.push(
            row![
                text(format!("{label}Hz"))
                    .size(11)
                    .width(Length::Fixed(42.0))
                    .color(palette.text_secondary),
                slider(-12.0..=12.0, gain, move |v| Message::SetEqBand(idx, v))
                    .step(0.5_f32)
                    .style(move |_, _| palette.slider_style(false)),
                text(format!("{gain:+.1}dB"))
                    .size(11)
                    .width(Length::Fixed(48.0))
                    .color(palette.text_primary),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }

    container(
        column![
            row![
                text("10-Band Audio Equalizer").size(15).color(palette.text_primary),
                Space::with_width(Length::Fill),
                button(text("x").size(12))
                    .padding([3, 8])
                    .style(move |_, st| palette.glass_button_style(st, false))
                    .on_press(Message::ToggleEqualizer),
            ]
            .align_y(Alignment::Center),
            preset_row,
            row![
                text("Preamp")
                    .size(12)
                    .width(Length::Fixed(52.0))
                    .color(palette.text_secondary),
                slider(-12.0..=12.0, preamp_db, Message::SetEqPreamp)
                    .step(0.5_f32)
                    .style(move |_, _| palette.slider_style(preamp_db > 6.0)),
                text(format!("{preamp_db:+.1}dB"))
                    .size(12)
                    .width(Length::Fixed(52.0))
                    .color(palette.accent),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            bands_col,
        ]
        .spacing(10),
    )
    .width(Length::Fixed(420.0))
    .padding(16)
    .style(move |_| palette.glass_panel_style(18.0, 0.95))
    .into()
}

/// Video & Subtitle Adjustments + Track Switcher popover.
pub fn view_video_tracks_popover<'a>(
    snapshot: &'a PlaybackSnapshot,
    adj: VideoAdjustments,
    hwdec_enabled: bool,
    palette: LiquidGlassPalette,
) -> Element<'a, Message> {
    let mut audio_row = row![text("Audio:").size(12).color(palette.text_secondary)]
        .spacing(6)
        .align_y(Alignment::Center);
    for track in snapshot.tracks.iter().filter(|t| t.kind == TrackKind::Audio) {
        let label = track
            .language
            .as_deref()
            .or(track.title.as_deref())
            .unwrap_or("Track");
        let caption = format!("#{} {label}", track.id);
        let selected = track.selected;
        let id = track.id;
        audio_row = audio_row.push(
            button(text(caption).size(11))
                .padding([4, 8])
                .style(move |_, st| palette.glass_button_style(st, selected))
                .on_press(Message::SelectAudioTrack(id)),
        );
    }

    let mut sub_row = row![
        text("Subs:").size(12).color(palette.text_secondary),
        button(text("Off").size(11))
            .padding([4, 8])
            .style(move |_, st| palette.glass_button_style(st, false))
            .on_press(Message::SelectSubtitleTrack(None)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    for track in snapshot
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Subtitle)
    {
        let label = track
            .language
            .as_deref()
            .or(track.title.as_deref())
            .unwrap_or("Sub");
        let caption = format!("#{} {label}", track.id);
        let selected = track.selected;
        let id = track.id;
        sub_row = sub_row.push(
            button(text(caption).size(11))
                .padding([4, 8])
                .style(move |_, st| palette.glass_button_style(st, selected))
                .on_press(Message::SelectSubtitleTrack(Some(id))),
        );
    }

    let aspects = [
        ("Auto", AspectRatio::Auto),
        ("16:9", AspectRatio::Ratio16x9),
        ("4:3", AspectRatio::Ratio4x3),
        ("2.39:1", AspectRatio::Ratio239x100),
        ("Fill", AspectRatio::Fill),
    ];
    let mut aspect_row = row![text("Aspect:").size(12).color(palette.text_secondary)]
        .spacing(6)
        .align_y(Alignment::Center);
    for (label, ratio) in aspects {
        let active = adj.aspect_ratio == ratio;
        aspect_row = aspect_row.push(
            button(text(label).size(11))
                .padding([4, 8])
                .style(move |_, st| palette.glass_button_style(st, active))
                .on_press(Message::SetAspectRatio(ratio)),
        );
    }

    container(
        column![
            row![
                text("Video, Audio & Subtitles").size(15).color(palette.text_primary),
                Space::with_width(Length::Fill),
                button(text("Reset").size(11))
                    .padding([4, 8])
                    .style(move |_, st| palette.glass_button_style(st, false))
                    .on_press(Message::ResetVideoAdjustments),
                button(text("x").size(12))
                    .padding([3, 8])
                    .style(move |_, st| palette.glass_button_style(st, false))
                    .on_press(Message::ToggleVideoPanel),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            audio_row,
            sub_row,
            row![
                button(text("Load External .srt/.ass").size(11))
                    .padding([5, 10])
                    .style(move |_, st| palette.glass_button_style(st, false))
                    .on_press(Message::OpenSubtitleDialog),
                button(text(if hwdec_enabled { "HWDec: On" } else { "HWDec: Off" }).size(11))
                    .padding([5, 10])
                    .style(move |_, st| palette.glass_button_style(st, hwdec_enabled))
                    .on_press(Message::ToggleHardwareDecoding),
                button(text(if adj.deinterlace { "Deint: On" } else { "Deint: Off" }).size(11))
                    .padding([5, 10])
                    .style(move |_, st| palette.glass_button_style(st, adj.deinterlace))
                    .on_press(Message::ToggleDeinterlace),
                button(text(format!("Rot: {}°", adj.rotation_deg)).size(11))
                    .padding([5, 10])
                    .style(move |_, st| palette.glass_button_style(st, adj.rotation_deg != 0))
                    .on_press(Message::RotateVideo90),
            ]
            .spacing(6),
            aspect_row,
            row![
                text("Brightness").size(11).width(Length::Fixed(68.0)).color(palette.text_secondary),
                slider(-50.0..=50.0, adj.brightness, Message::SetBrightness)
                    .style(move |_, _| palette.slider_style(false)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text("Contrast").size(11).width(Length::Fixed(68.0)).color(palette.text_secondary),
                slider(-50.0..=50.0, adj.contrast, Message::SetContrast)
                    .style(move |_, _| palette.slider_style(false)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text("Saturation").size(11).width(Length::Fixed(68.0)).color(palette.text_secondary),
                slider(-50.0..=50.0, adj.saturation, Message::SetSaturation)
                    .style(move |_, _| palette.slider_style(false)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text("Gamma").size(11).width(Length::Fixed(68.0)).color(palette.text_secondary),
                slider(-50.0..=50.0, adj.gamma, Message::SetGamma)
                    .style(move |_, _| palette.slider_style(false)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text(format!("Audio Delay: {:+}ms", snapshot.audio_delay_ms))
                    .size(11)
                    .color(palette.text_secondary),
                Space::with_width(Length::Fill),
                text(format!("Sub Delay: {:+}ms", snapshot.subtitle_delay_ms))
                    .size(11)
                    .color(palette.text_secondary),
            ],
        ]
        .spacing(8),
    )
    .width(Length::Fixed(460.0))
    .padding(16)
    .style(move |_| palette.glass_panel_style(18.0, 0.95))
    .into()
}

/// Open Network Stream URL modal (`Ctrl+N`).
pub fn view_stream_modal<'a>(
    url_input: &'a str,
    palette: LiquidGlassPalette,
) -> Element<'a, Message> {
    container(
        column![
            text("Open Network Stream").size(17).color(palette.text_primary),
            text("Supports HTTP/S, RTSP, RTMP, HLS (.m3u8), DASH, and YouTube URLs via yt-dlp.")
                .size(12)
                .color(palette.text_secondary),
            text_input("https://...", url_input)
                .on_input(Message::StreamUrlChanged)
                .on_submit(Message::SubmitStreamUrl)
                .padding(10)
                .size(13),
            row![
                Space::with_width(Length::Fill),
                button(text("Cancel").size(13))
                    .padding([7, 14])
                    .style(move |_, st| palette.glass_button_style(st, false))
                    .on_press(Message::ToggleStreamModal),
                button(text("Play Stream").size(13))
                    .padding([7, 16])
                    .style(move |_, st| palette.accent_button_style(st))
                    .on_press(Message::SubmitStreamUrl),
            ]
            .spacing(10),
        ]
        .spacing(12),
    )
    .width(Length::Fixed(480.0))
    .padding(20)
    .style(move |_| palette.glass_panel_style(20.0, 0.96))
    .into()
}

/// Idle Home Screen with Liquid Glass "Continue Watching" cards.
pub fn view_idle_home<'a>(
    recent: &'a [HistoryEntry],
    palette: LiquidGlassPalette,
) -> Element<'a, Message> {
    let mut cards = row![].spacing(12);
    for entry in recent.iter().take(4) {
        let pct = if entry.duration_secs > 1.0 {
            ((entry.position_secs / entry.duration_secs) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let uri = entry.uri.clone();
        let pos = entry.position_secs;
        let card = button(
            column![
                text(entry.title.as_str()).size(13).color(palette.text_primary),
                text(format!(
                    "{} / {} ({:.0}%)",
                    format_time(entry.position_secs),
                    format_time(entry.duration_secs),
                    pct
                ))
                .size(11)
                .color(palette.text_secondary),
            ]
            .spacing(4),
        )
        .width(Length::Fixed(210.0))
        .padding(12)
        .style(move |_, st| palette.glass_button_style(st, false))
        .on_press(Message::ResumeHistoryItem(uri, pos));
        cards = cards.push(card);
    }

    let mut content = column![
        text("Aether Player").size(34).color(palette.text_primary),
        text("Ultra-fast hardware-accelerated playback with Liquid Glass UI")
            .size(14)
            .color(palette.text_secondary),
        Space::with_height(10),
        row![
            button(text("Open Local File  (Ctrl+O)").size(14))
                .padding([10, 18])
                .style(move |_, st| palette.accent_button_style(st))
                .on_press(Message::OpenFileDialog),
            button(text("Open Network Stream  (Ctrl+N)").size(14))
                .padding([10, 18])
                .style(move |_, st| palette.glass_button_style(st, false))
                .on_press(Message::ToggleStreamModal),
        ]
        .spacing(12),
    ]
    .spacing(8)
    .align_x(Alignment::Center);

    if !recent.is_empty() {
        content = content
            .push(Space::with_height(18))
            .push(text("Continue Watching").size(14).color(palette.text_secondary))
            .push(cards);
    }

    container(content)
        .padding(32)
        .style(move |_| palette.glass_panel_style(24.0, 0.88))
        .into()
}
