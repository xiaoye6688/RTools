fn main() {
    for tool in ztools_builtin::TOOLS {
        println!("{}\t{}", tool.id, tool.name);
    }
}
