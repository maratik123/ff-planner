fn main() {
    let json =
        std::fs::read_to_string("data/building_dump.json").expect("building dump json must exist");
    let bytes = ff_planner_dump::encode(&json);
    let out = std::path::Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR must be set"))
        .join("building_dump.bin");
    std::fs::write(&out, &bytes).expect("write postcard dump");
    println!("cargo:rerun-if-changed=data/building_dump.json");
}
