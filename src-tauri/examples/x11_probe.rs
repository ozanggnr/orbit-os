//! Prints what a window manager sees of one of Orbit OS's windows, for the headless X11 suite
//! (`scripts/linux-x11-suite.sh`): `x11_probe describe <title>`, `x11_probe wait <title> <seconds>`,
//! `x11_probe workarea`. One `key=value` per line, so a shell script can compare them. Linux only.

#[cfg(target_os = "linux")]
mod probe_main {
    use std::process::ExitCode;
    use std::thread;
    use std::time::{Duration, Instant};

    use orbit_os_lib::shell::x11::probe::{describe, find_by_title, work_area, Report};
    use orbit_os_lib::shell::x11::InputShape;

    fn show(report: &Report) {
        let focus = match report.accepts_focus {
            Some(value) => value.to_string(),
            None => "unset".to_owned(),
        };
        let shape = match &report.input_shape {
            Some(InputShape::Empty) => "empty".to_owned(),
            Some(InputShape::Whole) => "whole".to_owned(),
            Some(InputShape::Rectangles(count)) => format!("rects:{count}"),
            None => "unknown".to_owned(),
        };
        let strut = report.strut.map_or_else(
            || "none".to_owned(),
            |values| values.map(|v| v.to_string()).join(","),
        );
        println!("type={}", report.window_type.join(","));
        println!("state={}", report.state.join(","));
        println!("focus={focus}");
        println!("shape={shape}");
        println!(
            "area={},{},{},{}",
            report.area.x, report.area.y, report.area.width, report.area.height
        );
        println!("strut={strut}");
        println!("mapped={}", report.mapped);
    }

    fn find_report(title: &str) -> Option<Report> {
        find_by_title(title).into_iter().find_map(describe)
    }

    pub fn run(arguments: &[String]) -> ExitCode {
        match arguments.first().map(String::as_str) {
            Some("describe") => match arguments.get(1).and_then(|title| find_report(title)) {
                Some(report) => {
                    show(&report);
                    ExitCode::SUCCESS
                }
                None => ExitCode::FAILURE,
            },
            Some("wait") => {
                let (Some(title), Some(seconds)) = (
                    arguments.get(1),
                    arguments.get(2).and_then(|s| s.parse::<u64>().ok()),
                ) else {
                    return ExitCode::from(2);
                };
                let deadline = Instant::now() + Duration::from_secs(seconds);
                while Instant::now() < deadline {
                    if find_report(title).is_some_and(|report| report.mapped) {
                        return ExitCode::SUCCESS;
                    }
                    thread::sleep(Duration::from_millis(200));
                }
                ExitCode::FAILURE
            }
            Some("workarea") => match work_area() {
                Some(area) => {
                    println!(
                        "workarea={},{},{},{}",
                        area.x, area.y, area.width, area.height
                    );
                    ExitCode::SUCCESS
                }
                None => ExitCode::FAILURE,
            },
            _ => ExitCode::from(2),
        }
    }
}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    probe_main::run(&arguments)
}

#[cfg(not(target_os = "linux"))]
fn main() {}
