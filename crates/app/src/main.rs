use tracing_subscriber::EnvFilter;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();
    j4m_app::app::run(j4m_app::compose::compose(), j4m_app::compose::opener());
}
