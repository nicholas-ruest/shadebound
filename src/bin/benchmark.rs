fn main() {
    let report = shadebound::held_out_benchmark().expect("held-out benchmark must execute");
    println!(
        "{}",
        serde_json::to_string_pretty(&report).expect("report serializes")
    );
    if !report.threshold_passed {
        std::process::exit(1);
    }
}
