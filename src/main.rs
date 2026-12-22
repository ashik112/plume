fn main() {
    // Scripts run on a thread with a big stack: see run::on_big_stack.
    std::process::exit(plume::run::on_big_stack(plume::cli::main));
}
