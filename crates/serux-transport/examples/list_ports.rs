//! Prints the serial ports this machine has, the way the app lists them.
//! `cargo run -p serux-transport --example list_ports`
use serux_transport::serial::list_ports;

fn main() {
    match list_ports() {
        Ok(ports) if ports.is_empty() => println!("no serial ports found"),
        Ok(ports) => {
            for p in ports {
                let fingerprint = p
                    .fingerprint()
                    .map_or_else(|| "(none)".to_owned(), |f| f.to_string());
                println!("{}\n    fingerprint: {fingerprint}", p.description());
            }
        }
        Err(e) => {
            eprintln!("could not list ports: {e}");
            std::process::exit(1);
        }
    }
}
