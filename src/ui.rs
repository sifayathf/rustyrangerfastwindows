// ================= src/ui.rs =================
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Layout, Direction, Constraint, Rect},
    widgets::{Block, Borders, BorderType, List, ListItem, Paragraph, Widget, Wrap},
    style::{Style, Color, Modifier},
    text::{Text, Line, Span},
};
use std::sync::Arc;
use crate::state::{AppState, DirLevel};
use crate::preview::{self, PreviewContent};

// ─────────────────────────────────────────────────────────────────────────────
// ImageWidget — renders a DynamicImage directly into the ratatui Buffer.
// ─────────────────────────────────────────────────────────────────────────────

struct ImageWidget {
    img:  Arc<image::DynamicImage>,
    zoom: f32,
}

impl Widget for ImageWidget {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width == 0 || area.height == 0 { return; }

        let (orig_w, orig_h) = (self.img.width(), self.img.height());
        let max_w = (area.width as u32).max(1);
        let max_h = (area.height as u32 * 2).max(1);

        // Target dimensions: preserve natural aspect ratio
        let mut target_w = (orig_w as f32 * self.zoom) as u32;
        let mut target_h = (orig_h as f32 * self.zoom) as u32;

        if self.zoom == 1.0 {
            // Keep native 1:1 if it fits inside the pane, otherwise scale down
            if target_w > max_w || target_h > max_h {
                let ratio_w = max_w as f32 / orig_w as f32;
                let ratio_h = max_h as f32 / orig_h as f32;
                let ratio = ratio_w.min(ratio_h);
                target_w = (orig_w as f32 * ratio) as u32;
                target_h = (orig_h as f32 * ratio) as u32;
            }
        } else {
            // Respect manual zoom factor
            let zoom_max_w = (max_w as f32 * self.zoom) as u32;
            let zoom_max_h = (max_h as f32 * self.zoom) as u32;
            if target_w > zoom_max_w || target_h > zoom_max_h {
                let ratio_w = zoom_max_w as f32 / orig_w as f32;
                let ratio_h = zoom_max_h as f32 / orig_h as f32;
                let ratio = ratio_w.min(ratio_h);
                target_w = (orig_w as f32 * ratio) as u32;
                target_h = (orig_h as f32 * ratio) as u32;
            }
        }

        target_w = target_w.max(1);
        target_h = target_h.max(1);

        let resized = self.img.resize(
            target_w, target_h,
            image::imageops::FilterType::Lanczos3,
        );
        let rgb = resized.to_rgb8();
        let (iw, ih) = rgb.dimensions();

        // Calculate offsets to center the image horizontally & vertically
        let dx = (area.width.saturating_sub(iw as u16)) / 2;
        let dy = (area.height.saturating_sub(((ih + 1) / 2) as u16)) / 2;

        for row in 0..area.height {
            for col in 0..area.width {
                if col < dx || col >= dx + iw as u16 || row < dy || row >= dy + ((ih + 1) / 2) as u16 {
                    continue;
                }

                let px = (col - dx) as u32;
                let top_y = (row - dy) as u32 * 2;
                let bot_y = top_y + 1;
                if px >= iw || top_y >= ih { continue; }

                let top = rgb.get_pixel(px, top_y);
                let bot = if bot_y < ih { *rgb.get_pixel(px, bot_y) }
                          else          { image::Rgb([0u8, 0, 0]) };

                let cell = buf.get_mut(area.x + col, area.y + row);
                cell.set_char('▀');
                cell.set_fg(Color::Rgb(top[0], top[1], top[2]));
                cell.set_bg(Color::Rgb(bot[0], bot[1], bot[2]));
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Top-level draw
// ─────────────────────────────────────────────────────────────────────────────

pub fn draw(f: &mut Frame, app: &AppState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // breadcrumb
            Constraint::Min(0),    // panes
            Constraint::Length(1), // status bar
        ])
        .split(f.size());

    draw_breadcrumb(f, app, chunks[0]);
    draw_panes(f, app, chunks[1]);
    draw_status_bar(f, app, chunks[2]);
}

// ─────────────────────────────────────────────────────────────────────────────
// Breadcrumb
// ─────────────────────────────────────────────────────────────────────────────

fn draw_breadcrumb(f: &mut Frame, app: &AppState, area: Rect) {
    let path = app.current().path.display().to_string();
    let label = if path == "\\\\drives" {
        " 💾  This PC — Drives".to_string()
    } else {
        format!(" 📁  {}", path)
    };
    let edit_badge = if app.edit_mode { "  ✏ EDITING  " } else { "" };

    let style = if app.edit_mode {
        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)
    };

    f.render_widget(
        Paragraph::new(format!("{}{}", label, edit_badge)).style(style),
        area,
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Multi-pane layout
// ─────────────────────────────────────────────────────────────────────────────

fn draw_panes(f: &mut Frame, app: &AppState, area: Rect) {
    let num   = app.levels.len();
    let start = if num > 4 { num - 4 } else { 0 };
    let panes = &app.levels[start..];
    let np    = panes.len();

    let has_preview = panes.last().map_or(false, |l| !l.files.is_empty());

    let n_cols = if has_preview { np + 1 } else { np };

    // Get the normalized column ratios from AppState!
    let start_idx = 5 - n_cols;
    let mut sub_ratios = app.column_ratios[start_idx..].to_vec();
    let sum: f32 = sub_ratios.iter().sum();
    if sum > 0.0 {
        for r in sub_ratios.iter_mut() {
            *r /= sum;
        }
    }

    let mut constraints: Vec<Constraint> = sub_ratios.iter().take(n_cols.saturating_sub(1)).map(|&r| {
        Constraint::Percentage((r * 100.0) as u16)
    }).collect();
    if n_cols > 0 {
        constraints.push(Constraint::Min(0));
    }

    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(constraints)
        .split(area);

    for (i, level) in panes.iter().enumerate() {
        draw_dir_pane(f, level, (start + i) == app.current_level, chunks[i]);
    }

    if has_preview {
        if let Some(current) = panes.last() {
            draw_preview_pane(f, app, current, chunks[np]);
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Directory column pane
// ─────────────────────────────────────────────────────────────────────────────

fn draw_dir_pane(f: &mut Frame, level: &DirLevel, is_current: bool, area: Rect) {
    let path_str = level.path.display().to_string();
    let title = if path_str == "\\\\drives" {
        "Drives".to_string()
    } else {
        level.path.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path_str.trim_end_matches(['/', '\\']).to_string())
    };

    let border_style = if is_current {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let visible_h    = area.height.saturating_sub(2) as usize;
    let scroll_start = if is_current && level.selected >= visible_h {
        level.selected - visible_h + 1
    } else { 0 };

    let items: Vec<ListItem> = level.files
        .iter()
        .enumerate()
        .skip(scroll_start)
        .take(visible_h)
        .map(|(i, p)| {
            let raw_name = p.path.file_name()
                .unwrap_or_else(|| p.path.as_os_str())
                .to_string_lossy()
                .to_string();

            let display = if p.is_dir {
                format!("📂 {}", raw_name)
            } else {
                let ext = p.path.extension().and_then(|s| s.to_str()).unwrap_or("");
                format!("{} {}", file_icon(ext), raw_name)
            };

            let is_selected = i == level.selected;
            if is_selected {
                let color = if is_current { Color::Cyan } else { Color::Rgb(88, 91, 112) };
                let fg_color = if is_current { Color::Black } else { Color::White };
                
                let display_width = if p.is_dir {
                    2 + 1 + raw_name.chars().count() // "📂" (2) + " " (1) + name
                } else {
                    let ext = p.path.extension().and_then(|s| s.to_str()).unwrap_or("");
                    let icon = file_icon(ext);
                    let icon_w = if icon.is_empty() { 0 } else { 2 };
                    icon_w + 1 + raw_name.chars().count()
                };

                let inner_w = (area.width as usize).saturating_sub(2);
                let pad_w = (inner_w.saturating_sub(3)).saturating_sub(display_width);
                let padded_text = format!(" {}{}", display, " ".repeat(pad_w));

                let spans = vec![
                    Span::styled("", Style::default().fg(color)),
                    Span::styled(padded_text, Style::default().fg(fg_color).bg(color).add_modifier(Modifier::BOLD)),
                    Span::styled("", Style::default().fg(color)),
                ];
                ListItem::new(Line::from(spans))
            } else {
                let style = if is_current {
                    Style::default().fg(Color::White)
                } else {
                    Style::default().fg(Color::DarkGray)
                };
                ListItem::new(format!("  {}", display)).style(style)
            }
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .title(format!(" {} ", if title.is_empty() { "/" } else { &title }))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(border_style),
    );
    f.render_widget(list, area);
}

// ─────────────────────────────────────────────────────────────────────────────
// Preview pane
// ─────────────────────────────────────────────────────────────────────────────

fn draw_preview_pane(f: &mut Frame, app: &AppState, level: &DirLevel, area: Rect) {
    if level.files.is_empty() {
        f.render_widget(
            Paragraph::new("Empty")
                .block(Block::default().title(" Preview ").borders(Borders::ALL).border_type(BorderType::Rounded))
                .style(Style::default().fg(Color::DarkGray)),
            area,
        );
        return;
    }

    let selected = &level.files[level.selected];

    // ── Directory preview ─────────────────────────────────────────────────────
    if selected.is_dir {
        let children   = preview::cached_list_dir(&selected.path);
        let dir_count  = children.iter().filter(|p| p.is_dir).count();
        let file_count = children.len() - dir_count;
        let img_count  = children.iter().filter(|p| {
            let ext = p.path.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
            matches!(ext.as_str(), "jpg"|"jpeg"|"png"|"gif"|"bmp"|"webp"|"tiff"|"tif")
        }).count();

        // Put stats in the title bar — compact, not taking content space
        let dir_name = selected.path.file_name()
            .unwrap_or_default().to_string_lossy().to_string();
        let stats_title = if img_count > 0 {
            format!(" {} │ {} dirs  {} files  {} imgs ", dir_name, dir_count, file_count, img_count)
        } else {
            format!(" {} │ {} dirs  {} files ", dir_name, dir_count, file_count)
        };

        let visible_h = area.height.saturating_sub(2) as usize;

        let items: Vec<ListItem> = children.iter()
            .take(visible_h)
            .map(|p| {
                let name = p.path.file_name()
                    .unwrap_or_else(|| p.path.as_os_str())
                    .to_string_lossy()
                    .to_string();
                let (icon, color) = if p.is_dir {
                    ("📂 ", Color::White)
                } else {
                    let ext = p.path.extension().and_then(|s| s.to_str()).unwrap_or("");
                    (file_icon(ext), Color::Rgb(180, 185, 200))
                };
                ListItem::new(format!("  {}{}", icon, name))
                    .style(Style::default().fg(color))
            })
            .collect();

        f.render_widget(
            List::new(items).block(
                Block::default()
                    .title(stats_title)
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(Style::default().fg(Color::Green)),
            ),
            area,
        );
        return;
    }

    // ── File preview ──────────────────────────────────────────────────────────
    let is_image = {
        let ext = selected.path.extension()
            .and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        matches!(ext.as_str(), "jpg"|"jpeg"|"png"|"bmp"|"gif"|"webp"|"tiff"|"tif"|"ico")
    };

    let name = selected.path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let meta = std::fs::metadata(&selected.path);
    let size_str = meta.as_ref()
        .map(|m| preview::human_size(m.len()))
        .unwrap_or_default();
    let ext = selected.path.extension().and_then(|s| s.to_str()).unwrap_or("").to_uppercase();

    let title = if is_image {
        let zoom_pct = (app.image_zoom * 100.0) as u32;
        let rot_str  = if app.image_rotation > 0 { format!(" ↺{}°", app.image_rotation) } else { String::new() };
        let flip_str = if app.image_flip_h { " ⇆" } else { "" };
        format!(" Preview │ {} │ {} ({}) │ {}%{}{}  (+/- · r/R · f · 0) ", name, size_str, ext, zoom_pct, rot_str, flip_str)
    } else if app.edit_mode {
        format!(" Preview │ {} │ {} │ ✏ EDITING (Ctrl+S:save · Esc:cancel) ", name, size_str)
    } else {
        let is_text = crate::state::is_text_or_code(&selected.path);
        if is_text {
            format!(" Preview │ {} │ {} │ e:edit · [/] or [?]:scroll ", name, size_str)
        } else {
            format!(" Preview │ {} │ {} ({}) ", name, size_str, ext)
        }
    };

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(if app.edit_mode {
            Style::default().fg(Color::Yellow)
        } else {
            Style::default().fg(Color::Green)
        });

    let inner = block.inner(area);
    f.render_widget(block, area);

    let scroll = app.preview_scroll as u16;

    match preview::render(&selected.path, app.image_rotation, app.image_flip_h) {
        PreviewContent::Text(txt) => {
            let para = Paragraph::new(txt)
                .wrap(Wrap { trim: false })
                .scroll((scroll, 0));
            if app.edit_mode {
                f.render_widget(
                    para.style(Style::default().fg(Color::White).bg(Color::Rgb(20, 18, 0))),
                    inner,
                );
            } else {
                f.render_widget(para, inner);
            }
        }
        PreviewContent::Highlighted(lines) => {
            let text = Text::from(lines);
            let para = Paragraph::new(text)
                .wrap(Wrap { trim: false })
                .scroll((scroll, 0));
            if app.edit_mode {
                f.render_widget(
                    para.style(Style::default().bg(Color::Rgb(20, 18, 0))),
                    inner,
                );
            } else {
                f.render_widget(para, inner);
            }
        }
        PreviewContent::Image(img) => {
            f.render_widget(ImageWidget { img, zoom: app.image_zoom }, inner);
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// File icons
// ─────────────────────────────────────────────────────────────────────────────

fn file_icon(ext: &str) -> &'static str {
    match ext.to_lowercase().as_str() {
        "rs"                                              => "🦀",
        "py"                                              => "🐍",
        "js"|"mjs"|"cjs"                                  => "📜",
        "ts"|"tsx"|"jsx"                                  => "📘",
        "html"|"htm"                                      => "🌐",
        "css"|"scss"|"sass"|"less"                        => "🎨",
        "json"|"toml"|"yaml"|"yml"                        => "⚙️ ",
        "sh"|"bash"|"zsh"|"ps1"|"bat"|"cmd"               => "⚡",
        "c"|"cpp"|"h"|"hpp"|"cc"                          => "🔧",
        "java"|"kt"|"kts"                                 => "☕",
        "go"                                              => "🐹",
        "rb"                                              => "💎",
        "php"                                             => "🐘",
        "swift"                                           => "🕊️ ",
        "cs"                                              => "🔷",
        "lua"                                             => "🌙",
        "sql"                                             => "🗄️ ",
        "txt"|"log"                                       => "📝",
        "md"|"markdown"|"rst"                             => "📖",
        "pdf"                                             => "📄",
        "docx"|"doc"|"odt"                                => "📘",
        "xlsx"|"xls"|"ods"|"csv"|"tsv"                    => "📊",
        "pptx"|"ppt"|"odp"                                => "📊",
        "ipynb"                                            => "📓",
        "rtf"                                              => "📄",
        "zip"|"7z"|"rar"                                  => "📦",
        "tar"|"gz"|"bz2"|"xz"|"zst"|"tgz"                => "📦",
        "iso"|"img"                                       => "💿",
        "jpg"|"jpeg"|"png"|"gif"|"bmp"|"webp"|"tiff"|"ico" => "🖼️ ",
        "svg"                                             => "🖼️ ",
        "mp4"|"mkv"|"avi"|"mov"|"webm"|"flv"|"wmv"       => "🎬",
        "mp3"|"flac"|"wav"|"ogg"|"aac"|"m4a"|"opus"      => "🎵",
        "exe"|"msi"                                       => "🖥️ ",
        "dll"|"so"|"dylib"                                => "🔩",
        "apk"|"ipa"                                       => "📱",
        "ttf"|"otf"|"woff"|"woff2"                        => "🔤",
        _                                                 => "📄",
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Status bar
// ─────────────────────────────────────────────────────────────────────────────

fn draw_status_bar(f: &mut Frame, app: &AppState, area: Rect) {
    let cur   = app.current();
    let count = cur.files.len();
    let pos   = if count > 0 { cur.selected + 1 } else { 0 };

    let text = if app.edit_mode {
        format!(" {}/{} │ ✏ EDIT MODE: Ctrl+S save · Esc cancel", pos, count.max(1))
    } else {
        format!(
            " {}/{} │ q:quit  ←↓↑→/hjkl  g/G:top/bot  ~:home  \\:drives  [/] or [?]:scroll  e:edit",
            pos, count.max(1)
        )
    };

    let style = if app.edit_mode {
        Style::default().fg(Color::Black).bg(Color::Yellow)
    } else {
        Style::default().fg(Color::Black).bg(Color::Gray)
    };

    f.render_widget(Paragraph::new(text).style(style), area);
}
