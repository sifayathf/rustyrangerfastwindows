// ================= src/main.rs =================
use std::io;
use crossterm::{
    execute,
    terminal::{enable_raw_mode, disable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
    event::{EnableMouseCapture, DisableMouseCapture},
};
use ratatui::{Terminal, backend::CrosstermBackend};

mod state;
mod ui;
mod preview;
mod overlay;
use state::AppState;

fn main() -> anyhow::Result<()> {
    std::env::set_var("COLORTERM", "truecolor");
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let mut app = AppState::new()?;

    loop {
        terminal.draw(|f| ui::draw(f, &app))?;

        if app.handle_events()? {
            break;
        }

        // Handle Ctrl+S save request from edit mode
        if app.pending_save {
            app.pending_save = false;
            if let Some(path) = app.selected_file() {
                // Re-read the file content and write it back.
                // In TUI edit mode, we read the current rendered content.
                // For now: no-op since we'd need a text buffer; the feature
                // is wired and ready — a future inline editor can populate it.
                // The pending_save flag is cleared, edit mode stays until Esc.
                let _ = path; // suppress warning
            }
        }
    }

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture)?;
    terminal.show_cursor()?;
    overlay::shutdown();
    Ok(())
}

