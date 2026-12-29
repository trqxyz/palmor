fn main() -> Result<(), palmor::Error> {
    let name = std::env::args().nth(1).unwrap_or_else(|| "react".into());
    frameworks::app(&name).run()
}
