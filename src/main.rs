mod app;

fn main() -> cosmic::iced::Result {
    let settings = cosmic::app::Settings::default()
        .size(cosmic::iced::Size::new(560.0, 640.0))
        .size_limits(
            cosmic::iced::Limits::NONE
                .min_width(380.0)
                .min_height(320.0),
        );
    cosmic::app::run_single_instance::<app::AppModel>(settings, app::Flags)
}
