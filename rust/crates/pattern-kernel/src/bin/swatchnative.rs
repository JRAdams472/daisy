//! Native swatch parity driver (#32 bullet 11): runs the same JSON request
//! through the native kernel entry point and prints the JSON response for
//! comparison against the wasm32 output.
use pattern_kernel::api::perform_swatch_work_json;

fn main() {
    let request = std::env::args().nth(1).expect("request JSON argument");
    match perform_swatch_work_json(&request) {
        Ok(response) => println!("{response}"),
        Err(error) => {
            eprintln!("swatch work failed: {error}");
            std::process::exit(1);
        }
    }
}
