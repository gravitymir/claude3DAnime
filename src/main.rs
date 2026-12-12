//! clawd — всё хозяйство claude3DAnime одной программой:
//!   clawd serve [порт]          — сервер мультика (по умолчанию 9023)
//!   clawd render <сценарий|-> [имя] [--fps ..] ...  — ролик в mp4 через headless Chrome
//!   clawd timeline --repo <путь> [--glb] ...        — лента событий для мультика
//!   clawd statusline            — строка состояния Claude Code: лимиты 5H/WEEK и журнал замеров
//!   clawd city --repo <путь>    — история кода для сцены «город у реки» (city.html)
//!   clawd stats [--json путь]   — статистика как во вкладке Stats, по дням
//!   clawd usage <5H %> <WEEK %> — замер лимитов вручную (сколько израсходовано) в тот же журнал
mod city;
mod render;
mod serve;
mod stats;
mod statusline;
mod timeline;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = if args.is_empty() { &args[..] } else { &args[1..] };
    let code = match args.first().map(String::as_str) {
        Some("serve") => serve::main(rest),
        Some("render") => render::main(rest),
        Some("timeline") => timeline::main(rest),
        Some("statusline") => statusline::main(rest),
        Some("usage") => statusline::manual(rest),
        Some("stats") => stats::main(rest),
        Some("city") => city::main(rest),
        _ => {
            eprintln!("clawd serve [порт] | render <сценарий|-> [имя] [опции] | timeline --repo <путь> [опции] | statusline | usage [<5H %> <WEEK %>] | stats [--json путь] | city --repo <путь>");
            2
        }
    };
    std::process::exit(code);
}
