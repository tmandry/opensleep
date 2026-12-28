use super::*;

// TODO more testing (esp for MQTT)

#[tokio::test]
async fn test_load_solo_config() {
    let config = Config::load("example_solo.ron").await.unwrap();
    assert_eq!(config.timezone.iana_name().unwrap(), "America/New_York");
    assert!(!config.away_mode);
    assert!(config.left_enabled);
    assert!(config.right_enabled);
    assert_eq!(config.left_target, None);
    assert_eq!(config.right_target, None);
    match &config.profile {
        Some(SidesConfig::Solo(profile)) => {
            assert_eq!(profile.temperatures, vec![27., 29., 31.]);
        }
        _ => panic!("Expected solo profile"),
    }
}

#[tokio::test]
async fn test_load_couples_config() {
    let config = Config::load("example_couples.ron").await.unwrap();
    assert_eq!(config.timezone.iana_name().unwrap(), "America/New_York");
    assert!(!config.away_mode);
    match &config.profile {
        Some(SidesConfig::Couples { left, right }) => {
            assert_eq!(left.temperatures, vec![27., 29., 31.]);
            assert_eq!(right.temperatures, vec![27., 29., 31.]);
        }
        _ => panic!("Expected couples profile"),
    }
}

#[tokio::test]
async fn test_load_manual_config() {
    let config = Config::load("example_manual.ron").await.unwrap();
    assert_eq!(config.profile, None);
    assert_eq!(config.water_alert, WaterAlertConfig::default());
    assert!(!config.water_alert.show_when_active);
    assert_eq!(config.left_target, Some(25.0));
    assert_eq!(config.right_target, Some(23.0));
    assert!(config.left_enabled);
    assert!(config.right_enabled);
}
