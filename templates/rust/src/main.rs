fn main() {
    println!("{% if options["chinese_programming"] and options["repo_lang"] | default("zh") != "en" %}你好，{{ project_name }}！{% else %}Hello, {{ project_name }}!{% endif %}");
}
