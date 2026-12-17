use tracing_subscriber::EnvFilter;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();
    let ports = j4m_app::compose::compose();
    let picker = j4m_app::compose::folder_picker(&ports.overrides);
    j4m_app::app::run(ports, j4m_app::compose::opener(), picker);
}
