use thiserror::Error;

#[derive(Error, Debug)]
pub enum FetchError {
    #[error("newtwork error: {0}")]
    Network(#[from] reqwest::Error),

    #[error("no GP data found for NORAD ID {0}")]
    NotFound(u32),

    // sgp4 already gives structured error we are just wrapping in String
    #[error("failed to parse TLE data: {0}")]
    TleParse(String), 

    #[error("failed to initialize SGP4 propagator: {0}")]
    Sgp4Init(String),
}

#[derive(Error, Debug)]
pub enum ScreeningError {
    #[error("{name} data is expired ({age_days:.1} days old")]
    StaleData { name: String, age_days: f64 },

    #[error("SGP4 propagation failed: {0}")]
    PropagationFailed(String),
}