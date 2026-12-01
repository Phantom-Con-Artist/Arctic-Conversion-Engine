use std::env;
use std::fs;
use std::io::{self, Read};
use std::process;

use arctic_core::{ipynb_to_py, merge_py_into_ipynb, parse_ipynb, py_to_ipynb, ConvertOptions};

fn print_usage() {
    eprintln!(
        "Arctic Conversion Engine CLI v{}\n\n\
         Usage:\n  \
           arctic to-py <input.ipynb|-> [-o <output.py>]\n  \
           arctic to-ipynb <input.py|-> [-o <output.ipynb>] [--merge <existing.ipynb>]\n  \
           arctic verify <input.ipynb>",
        env!("CARGO_PKG_VERSION")
    );
}

fn read_input(path: &str) -> io::Result<String> {
    if path == "-" {
        let mut buf = String::new();
        io::stdin().read_to_string(&mut buf)?;
        Ok(buf)
    } else {
        fs::read_to_string(path)
    }
}

fn write_output(path: Option<&str>, content: &str) -> io::Result<()> {
    match path {
        Some(p) => fs::write(p, content),
        None => {
            print!("{content}");
            Ok(())
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_usage();
        return;
    }

    let cmd = args[0].as_str();
    let opts = ConvertOptions::default();

    let result = match cmd {
        "to-py" => {
            if args.len() < 2 {
                print_usage();
                process::exit(2);
            }
            let input_path = &args[1];
            let mut out_path: Option<&str> = None;
            let mut i = 2;
            while i < args.len() {
                if args[i] == "-o" && i + 1 < args.len() {
                    out_path = Some(&args[i + 1]);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let src = read_input(input_path).unwrap_or_else(|e| {
                eprintln!("error reading '{input_path}': {e}");
                process::exit(1);
            });
            ipynb_to_py(&src, &opts).map(|res| {
                for d in &res.diagnostics {
                    eprintln!("[{:?}] {}: {}", d.severity, d.code, d.message);
                }
                if let Err(e) = write_output(out_path, &res.value) {
                    eprintln!("error writing output: {e}");
                    process::exit(1);
                }
            })
        }
        "to-ipynb" => {
            if args.len() < 2 {
                print_usage();
                process::exit(2);
            }
            let input_path = &args[1];
            let mut out_path: Option<&str> = None;
            let mut merge_path: Option<&str> = None;
            let mut i = 2;
            while i < args.len() {
                if args[i] == "-o" && i + 1 < args.len() {
                    out_path = Some(&args[i + 1]);
                    i += 2;
                } else if args[i] == "--merge" && i + 1 < args.len() {
                    merge_path = Some(&args[i + 1]);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let src = read_input(input_path).unwrap_or_else(|e| {
                eprintln!("error reading '{input_path}': {e}");
                process::exit(1);
            });
            let conv = match merge_path {
                Some(mp) => {
                    let existing = fs::read_to_string(mp).unwrap_or_else(|e| {
                        eprintln!("error reading merge target '{mp}': {e}");
                        process::exit(1);
                    });
                    merge_py_into_ipynb(&src, &existing, &opts)
                }
                None => py_to_ipynb(&src, &opts),
            };
            conv.map(|res| {
                for d in &res.diagnostics {
                    eprintln!("[{:?}] {}: {}", d.severity, d.code, d.message);
                }
                if let Err(e) = write_output(out_path, &res.value) {
                    eprintln!("error writing output: {e}");
                    process::exit(1);
                }
            })
        }
        "verify" => {
            if args.len() < 2 {
                print_usage();
                process::exit(2);
            }
            let src = read_input(&args[1]).unwrap_or_else(|e| {
                eprintln!("error reading '{}': {e}", args[1]);
                process::exit(1);
            });
            (|| -> Result<(), arctic_core::EngineError> {
                let orig = parse_ipynb(&src, &opts)?.value;
                let py = ipynb_to_py(&src, &opts)?.value;
                let back = py_to_ipynb(&py, &opts)?.value;
                let rt = parse_ipynb(&back, &opts)?.value;
                if orig.cells.len() != rt.cells.len() {
                    eprintln!(
                        "FAIL: cell count mismatch ({} vs {})",
                        orig.cells.len(),
                        rt.cells.len()
                    );
                    process::exit(1);
                }
                for (i, (a, b)) in orig.cells.iter().zip(rt.cells.iter()).enumerate() {
                    if a.id != b.id || a.cell_type != b.cell_type || a.source != b.source {
                        eprintln!("FAIL: cell {i} drifted during round-trip");
                        process::exit(1);
                    }
                }
                println!("OK: strict round-trip verified ({} cells)", orig.cells.len());
                Ok(())
            })()
        }
        _ => {
            print_usage();
            process::exit(2);
        }
    };

    if let Err(err) = result {
        eprintln!("conversion error: {err}");
        process::exit(1);
    }
}
