use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::app::App;
use crate::config::VisualizerMode;

pub fn render(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(30), Constraint::Percentage(70)])
        .split(area);
    let right_sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(8), Constraint::Length(10)])
        .split(columns[1]);

    render_left_column(frame, app, columns[0]);
    render_right_column(frame, app, right_sections[0]);
    match app.config.visualizer_mode {
        VisualizerMode::Bars => render_wave_bars(frame, app, right_sections[1]),
        VisualizerMode::Spectrum => render_spectrum(frame, app, right_sections[1]),
    }
}

fn render_left_column(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let state = app.playback_state_label();
    let volume = app.volume_percent();
    let is_muted = app.is_muted();
    let mute_mode = app.mute_label();
    let random_mode = app.shuffle_label();
    let full_random_mode = app.full_random_label();
    let favorites_filter = if app.station_favorites_only() {
        "ON"
    } else {
        "OFF"
    };
    let favorites = app.favorites_count();

    let state_icon = match state {
        "Playing" => "[>]",
        "Paused" => "[||]",
        "Stopped" => "[x]",
        "Connecting" => "[...]",
        _ => "[?]",
    };

    let mut lines = vec![Line::from(vec![
        Span::styled(
            format!("{} State: ", state_icon),
            Style::default().fg(Color::Green),
        ),
        Span::raw(state),
    ])];

    if let Some(progress) = app.connection_progress_label() {
        lines.push(Line::from(Span::styled(
            format!("  {}", progress),
            Style::default().fg(Color::Yellow),
        )));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("[R] Random: ", Style::default().fg(Color::Cyan)),
        Span::raw(random_mode),
    ]));
    lines.push(Line::from(vec![
        Span::styled("[F] FullRnd: ", Style::default().fg(Color::Cyan)),
        Span::raw(full_random_mode),
    ]));
    lines.push(Line::from(vec![
        Span::styled("[M] Mute: ", Style::default().fg(Color::Cyan)),
        Span::raw(mute_mode),
    ]));
    lines.push(Line::from(vec![
        Span::styled("[*] FavFilter: ", Style::default().fg(Color::Cyan)),
        Span::raw(favorites_filter),
    ]));
    lines.push(Line::from(""));

    let volume_bar = if is_muted {
        String::from("MUTED")
    } else {
        format!("{}%", volume)
    };
    lines.push(Line::from(vec![
        Span::styled("Volume: ", Style::default().fg(Color::Cyan)),
        Span::styled(volume_bar, Style::default().fg(Color::Yellow)),
    ]));

    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("[*] Favorites: ", Style::default().fg(Color::Magenta)),
        Span::raw(favorites.to_string()),
    ]));

    let widget = Paragraph::new(lines).block(
        Block::default()
            .title(format!("{} - Player", app.app_title()))
            .borders(Borders::LEFT | Borders::RIGHT | Borders::BOTTOM | Borders::TOP),
    );

    frame.render_widget(widget, area);
}

fn render_right_column(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let station_name = app.selected_station_name().unwrap_or("<none>");
    let favorite_status = match app.selected_station_is_favorite() {
        Some(true) => ("Yes", Color::Green),
        Some(false) => ("No", Color::Red),
        None => ("N/A", Color::DarkGray),
    };
    let (artist, title) = app.icy_artist_title();
    let artist = artist.unwrap_or_else(|| String::from("--"));
    let title = title.unwrap_or_else(|| String::from("--"));
    let bitrate = app.stream_bitrate_label();
    let human_quality = app.stream_human_quality_label();
    let url = app.selected_station_url().unwrap_or("<none>");
    let m3u_name = app.current_playlist_with_location_label();
    let status = app.status.as_str();

    let lines = vec![
        Line::from(vec![
            Span::styled(
                "Station: ",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(station_name),
        ]),
        Line::from(vec![
            Span::styled(
                "Favorite: ",
                Style::default()
                    .fg(Color::Magenta)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(favorite_status.0, Style::default().fg(favorite_status.1)),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                "Artist: ",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(artist),
        ]),
        Line::from(vec![
            Span::styled(
                "Title: ",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(title),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                "Bitrate: ",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(bitrate),
        ]),
        Line::from(vec![
            Span::styled(
                "Format: ",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(human_quality),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                "URL: ",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(url),
        ]),
        Line::from(vec![
            Span::styled(
                "M3U: ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(m3u_name),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled("Status: ", Style::default().fg(Color::Magenta)),
            Span::raw(status),
        ]),
        Line::from(vec![
            Span::styled(
                "Help: ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("press ? | C copy artist/title"),
        ]),
    ];

    let widget =
        Paragraph::new(lines).block(Block::default().title("Now Playing").borders(Borders::ALL));

    frame.render_widget(widget, area);
}

fn render_wave_bars(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let (peak, energy) = app.waveform_levels();
    let width = area.width.saturating_sub(12) as usize;
    let mut lines = vec![
        gradient_bar_line("Peak", peak, width),
        gradient_bar_line("Energy", energy, width),
    ];
    while lines.len() < area.height.saturating_sub(2) as usize {
        lines.push(Line::default());
    }
    let widget = Paragraph::new(lines).block(
        Block::default()
            .title("Audio Visualizer - Bars [V to switch]")
            .borders(Borders::ALL),
    );
    frame.render_widget(widget, area);
}

fn render_spectrum(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let spectrum = app.spectrum_levels();
    let available_width = area.width.saturating_sub(2) as usize;
    let bar_count = available_width.max(1);
    let bars: Vec<f32> = (0..bar_count)
        .map(|index| {
            if bar_count <= spectrum.len() {
                let start = index * spectrum.len() / bar_count;
                let end = ((index + 1) * spectrum.len() / bar_count).max(start + 1);
                return spectrum[start..end].iter().copied().fold(0.0_f32, f32::max);
            }

            let position = index as f32 * (spectrum.len() - 1) as f32 / (bar_count - 1) as f32;
            let lower = position.floor() as usize;
            let upper = position.ceil() as usize;
            let fraction = position - lower as f32;
            spectrum[lower] + (spectrum[upper] - spectrum[lower]) * fraction
        })
        .collect();
    let chart_rows = area.height.saturating_sub(3).clamp(1, 7) as usize;
    let dimmed = app.playback_state_label() != "Playing";
    let mut lines = Vec::with_capacity(chart_rows + 1);

    for row in 0..chart_rows {
        let threshold = (chart_rows - row) as f32 / chart_rows as f32;
        let spans = bars
            .iter()
            .map(|level| {
                if *level >= threshold {
                    Span::styled(
                        "█",
                        Style::default().fg(if dimmed {
                            Color::DarkGray
                        } else {
                            gradient_color(level.clamp(0.0, 1.0))
                        }),
                    )
                } else {
                    Span::styled("·", Style::default().fg(Color::DarkGray))
                }
            })
            .collect::<Vec<_>>();
        lines.push(Line::from(spans));
    }
    lines.push(Line::from(Span::styled(
        frequency_labels(bar_count),
        Style::default().fg(Color::Cyan),
    )));

    let widget = Paragraph::new(lines).block(
        Block::default()
            .title("Audio Visualizer - Spectrum [V to switch]")
            .borders(Borders::ALL),
    );

    frame.render_widget(widget, area);
}

fn frequency_labels(width: usize) -> String {
    let labels = [
        ("40", 0.02),
        ("250", 0.22),
        ("1k", 0.43),
        ("4k", 0.68),
        ("16k", 0.94),
    ];
    let mut chars = vec![' '; width];
    for (label, position) in labels {
        let start = ((width as f32 - 1.0) * position).round() as usize;
        if start >= width || label.len() >= width {
            continue;
        }
        let start = start.min(width - label.len());
        for (offset, ch) in label.chars().enumerate() {
            chars[start + offset] = ch;
        }
    }
    chars.into_iter().collect()
}

fn gradient_color(level: f32) -> Color {
    if level < 0.5 {
        Color::Green
    } else if level < 0.8 {
        Color::Yellow
    } else {
        Color::Red
    }
}

fn gradient_bar_line(label: &str, level: f32, width: usize) -> Line<'static> {
    let filled = ((width as f32) * level.clamp(0.0, 1.0)).round() as usize;
    let mut spans = Vec::with_capacity(width + 1);
    spans.push(Span::styled(
        format!("{label:>6}: "),
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    ));
    for index in 0..width {
        let style = if index < filled {
            Style::default().fg(bar_gradient_color(index, width))
        } else {
            Style::default().fg(Color::DarkGray)
        };
        spans.push(Span::styled(if index < filled { "═" } else { "·" }, style));
    }
    Line::from(spans)
}

fn bar_gradient_color(index: usize, width: usize) -> Color {
    let position = if width <= 1 {
        0.0
    } else {
        index as f32 / (width - 1) as f32
    };
    if position < 0.5 {
        Color::Green
    } else if position < 0.8 {
        Color::Yellow
    } else {
        Color::Red
    }
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::render;
    use crate::app::App;
    use crate::config::VisualizerMode;

    #[test]
    fn renders_both_visualizers_at_different_terminal_sizes() {
        let mut app = App::new().unwrap();
        for (width, height) in [(10, 5), (40, 12), (120, 40)] {
            for mode in [VisualizerMode::Bars, VisualizerMode::Spectrum] {
                app.config.visualizer_mode = mode;
                let backend = TestBackend::new(width, height);
                let mut terminal = Terminal::new(backend).unwrap();
                terminal
                    .draw(|frame| render(frame, &app, frame.area()))
                    .unwrap();
            }
        }
    }
}
