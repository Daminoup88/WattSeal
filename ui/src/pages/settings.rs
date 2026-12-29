use iced::{
    Alignment, Element, Length,
    widget::{Button, Column, Container, Row, Text, button, pick_list, text_input, toggler},
};

use crate::{
    components::helpers::separator,
    message::Message,
    styles::{
        button::ButtonStyle,
        container::ContainerStyle,
        style_constants::{
            FONT_BOLD, FONT_SIZE_BODY, FONT_SIZE_HEADER, FONT_SIZE_SMALL, FONT_SIZE_SUBTITLE, PADDING_MEDIUM,
            PADDING_XLARGE, SPACING_LARGE, SPACING_SMALL, SPACING_XLARGE,
        },
        text::TextStyle,
        toggler::TogglerStyle,
    },
    themes::AppTheme,
    translations::{
        TranslatedCarbonIntensity, TranslatedCloseBehavior, TranslatedElectricityCost, TranslatedPsuEfficiency,
        TranslatedTheme, custom_carbon_invalid, custom_carbon_placeholder, custom_kwh_cost_placeholder,
        custom_psu_efficiency_invalid, custom_psu_efficiency_placeholder, kwh_cost_invalid, modal_close,
        settings_carbon_intensity, settings_check_for_updates, settings_close_behavior, settings_electricity_cost,
        settings_general, settings_language, settings_launch_on_startup, settings_open_data_and_logs_folder,
        settings_open_data_folder, settings_open_logs_folder, settings_psu_efficiency, settings_theme, settings_title,
        setup_choose_carbon, setup_choose_electricity, setup_choose_language, setup_choose_psu_efficiency,
        setup_confirm, setup_welcome_title,
    },
    types::{AppLanguage, CarbonIntensity, Currency, ElectricityCost, PsuEfficiency},
};
/// Settings modal for theme, language, carbon intensity, and electricity cost.
pub struct SettingsPage {}

impl SettingsPage {
    pub fn new() -> Self {
        Self {}
    }

    pub fn view<'a>(
        &'a self,
        theme: AppTheme,
        language: AppLanguage,
        carbon_intensity: CarbonIntensity,
        custom_carbon_input: &'a str,
        electricity_cost: ElectricityCost,
        custom_kwh_cost_input: &'a str,
        psu_efficiency: PsuEfficiency,
        custom_psu_efficiency_input: &'a str,
        launch_on_startup: bool,
        close_behavior: common::CloseBehavior,
        check_for_updates: bool,
    ) -> Element<'a, Message, AppTheme> {
        let title = Text::new(settings_title(language))
            .size(FONT_SIZE_HEADER)
            .font(FONT_BOLD)
            .width(Length::Fill);

        let subtitle = Text::new(settings_general(language))
            .size(FONT_SIZE_SUBTITLE)
            .class(TextStyle::Muted);

        let theme_row = settings_row(
            settings_theme(language),
            pick_list(
                TranslatedTheme::all(language),
                Some(TranslatedTheme::new(theme, language)),
                |tt| Message::ChangeTheme(tt.theme),
            )
            .width(Length::FillPortion(3))
            .padding(PADDING_MEDIUM)
            .into(),
        );

        let language_row = settings_row(
            settings_language(language),
            pick_list(AppLanguage::all(), Some(language), Message::ChangeLanguage)
                .width(Length::FillPortion(3))
                .padding(PADDING_MEDIUM)
                .into(),
        );

        let carbon_row = carbon_intensity_row(language, carbon_intensity, custom_carbon_input);
        let kwh_row = electricity_cost_row(language, electricity_cost, custom_kwh_cost_input);
        let psu_row = psu_efficiency_row(language, psu_efficiency, custom_psu_efficiency_input);

        let close_button: Button<'_, Message, AppTheme> = button(Text::new(modal_close(language)).size(FONT_SIZE_BODY))
            .class(ButtonStyle::Standard)
            .on_press(Message::CloseSettings);

        let top_row = Row::new()
            .spacing(SPACING_LARGE)
            .align_y(Alignment::Center)
            .push(title)
            .push(close_button);

        let mut content = Column::new()
            .spacing(SPACING_LARGE)
            .align_x(Alignment::Start)
            .push(top_row)
            .push(subtitle)
            .push(theme_row)
            .push(language_row);

        if common::autostart::is_supported() {
            content = content
                .push(separator())
                .push(launch_on_startup_row(language, launch_on_startup))
                .push(separator());
        }

        let content = content
            .push(settings_row(
                settings_close_behavior(language),
                pick_list(
                    TranslatedCloseBehavior::all(language),
                    Some(TranslatedCloseBehavior::new(close_behavior, language)),
                    |choice| Message::ChangeCloseBehavior(choice.behavior),
                )
                .width(Length::FillPortion(3))
                .padding(PADDING_MEDIUM)
                .into(),
            ))
            .push(settings_row(
                settings_check_for_updates(language),
                toggler(check_for_updates)
                    .on_toggle(Message::ToggleCheckForUpdates)
                    .class(TogglerStyle::Standard)
                    .into(),
            ))
            .push(carbon_row)
            .push(kwh_row)
            .push(psu_row)
            .push(folders_row(language));

        Container::new(content)
            .width(Length::Fixed(520.0))
            .padding(PADDING_XLARGE)
            .class(ContainerStyle::ModalCard)
            .into()
    }

    pub fn setup_view<'a>(
        &'a self,
        language: AppLanguage,
        carbon_intensity: CarbonIntensity,
        custom_carbon_input: &'a str,
        electricity_cost: ElectricityCost,
        custom_kwh_cost_input: &'a str,
        psu_efficiency: PsuEfficiency,
        custom_psu_efficiency_input: &'a str,
        launch_on_startup: bool,
    ) -> Element<'a, Message, AppTheme> {
        let title = Text::new(setup_welcome_title(language))
            .size(FONT_SIZE_HEADER)
            .font(FONT_BOLD)
            .width(Length::Fill);

        let lang_label = Text::new(setup_choose_language(language)).size(FONT_SIZE_BODY);
        let lang_picker = pick_list(AppLanguage::all(), Some(language), Message::ChangeLanguage)
            .width(Length::Fill)
            .padding(8);

        let launch_row_inline: Option<Element<'a, Message, AppTheme>> = if common::autostart::is_supported() {
            Some(launch_on_startup_row(language, launch_on_startup))
        } else {
            None
        };

        let ci_label = Text::new(setup_choose_carbon(language)).size(FONT_SIZE_BODY);
        let ci_picker = pick_list(
            TranslatedCarbonIntensity::all(language),
            Some(TranslatedCarbonIntensity::new(carbon_intensity, language)),
            |tci| Message::ChangeCarbonIntensity(tci.intensity),
        )
        .width(Length::Fill)
        .padding(8);

        let custom_input_valid = custom_carbon_input.parse::<f64>().ok().filter(|&v| v > 0.0).is_some();
        let carbon_section: Element<'_, Message, AppTheme> = if carbon_intensity.is_custom() {
            let input = text_input(custom_carbon_placeholder(language), custom_carbon_input)
                .on_input(Message::CustomCarbonInput)
                .width(Length::Fill)
                .padding(8);
            let input_row = Row::new()
                .spacing(4)
                .align_y(Alignment::Center)
                .push(input)
                .push(Text::new("g/kWh").size(FONT_SIZE_SMALL).class(TextStyle::Muted));
            let mut col = Column::new().spacing(SPACING_SMALL).push(ci_picker).push(input_row);
            if !custom_carbon_input.is_empty() && !custom_input_valid {
                col = col.push(
                    Text::new(custom_carbon_invalid(language))
                        .size(FONT_SIZE_SMALL)
                        .class(TextStyle::Muted),
                );
            }
            col.into()
        } else {
            ci_picker.into()
        };

        let custom_kwh_valid = custom_kwh_cost_input
            .parse::<f64>()
            .ok()
            .filter(|&v| v >= 0.0)
            .is_some();
        let ec_label = Text::new(setup_choose_electricity(language)).size(FONT_SIZE_BODY);
        let ec_picker = pick_list(
            TranslatedElectricityCost::all(language),
            Some(TranslatedElectricityCost::new(electricity_cost, language)),
            |tec| Message::ChangeElectricityCost(tec.cost),
        )
        .width(Length::Fill)
        .padding(8);

        let electricity_section: Element<'_, Message, AppTheme> = if electricity_cost.is_custom() {
            let input = text_input(custom_kwh_cost_placeholder(language), custom_kwh_cost_input)
                .on_input(Message::CustomKwhCostInput)
                .width(Length::Fill)
                .padding(8);
            let currency_picker = pick_list(
                Currency::ALL,
                Some(electricity_cost.currency()),
                Message::ChangeCustomCurrency,
            )
            .padding(8);
            let mut col = Column::new().spacing(SPACING_SMALL).push(ec_picker).push(
                Row::new()
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .push(input.width(Length::FillPortion(2)))
                    .push(currency_picker.width(Length::FillPortion(2)))
                    .push(Text::new("/kWh").size(FONT_SIZE_SMALL).class(TextStyle::Muted)),
            );
            if !custom_kwh_cost_input.is_empty() && !custom_kwh_valid {
                col = col.push(
                    Text::new(kwh_cost_invalid(language, electricity_cost.currency_symbol))
                        .size(FONT_SIZE_SMALL)
                        .class(TextStyle::Muted),
                );
            }
            col.into()
        } else {
            ec_picker.into()
        };

        let custom_psu_valid = custom_psu_efficiency_input
            .parse::<f64>()
            .ok()
            .filter(|&v| v > 0.0 && v <= 1.0)
            .is_some();
        let psu_label = Text::new(setup_choose_psu_efficiency(language)).size(FONT_SIZE_BODY);
        let psu_picker = pick_list(
            TranslatedPsuEfficiency::all(language),
            Some(TranslatedPsuEfficiency::new(psu_efficiency, language)),
            |tp| Message::ChangePsuEfficiency(tp.efficiency),
        )
        .width(Length::Fill)
        .padding(8);
        let psu_section: Element<'_, Message, AppTheme> = if psu_efficiency.is_custom() {
            let input = text_input(custom_psu_efficiency_placeholder(language), custom_psu_efficiency_input)
                .on_input(Message::CustomPsuEfficiencyInput)
                .width(Length::Fill)
                .padding(8);
            let mut col = Column::new().spacing(SPACING_SMALL).push(psu_picker).push(input);
            if !custom_psu_efficiency_input.is_empty() && !custom_psu_valid {
                col = col.push(
                    Text::new(custom_psu_efficiency_invalid(language))
                        .size(FONT_SIZE_SMALL)
                        .class(TextStyle::Muted),
                );
            }
            col.into()
        } else {
            psu_picker.into()
        };

        let can_confirm = (!carbon_intensity.is_custom() || custom_input_valid)
            && (!electricity_cost.is_custom() || custom_kwh_valid)
            && (!psu_efficiency.is_custom() || custom_psu_valid);
        let confirm_btn = button(Text::new(setup_confirm(language)).size(FONT_SIZE_BODY))
            .class(ButtonStyle::Standard)
            .on_press_maybe(can_confirm.then_some(Message::ConfirmSetup));

        let mut content = Column::new()
            .spacing(SPACING_LARGE)
            .align_x(Alignment::Start)
            .push(title)
            .push(lang_label)
            .push(lang_picker);

        if let Some(launch_row_inline) = launch_row_inline {
            content = content.push(separator()).push(launch_row_inline).push(separator());
        }

        let content = content
            .push(ci_label)
            .push(carbon_section)
            .push(ec_label)
            .push(electricity_section)
            .push(psu_label)
            .push(psu_section)
            .push(confirm_btn);

        Container::new(content)
            .width(Length::Fixed(520.0))
            .padding(PADDING_XLARGE)
            .class(ContainerStyle::ModalCard)
            .into()
    }
}

/// Renders a label + single widget row, consistent with all settings rows.
fn settings_row<'a>(label: &'a str, control: Element<'a, Message, AppTheme>) -> Element<'a, Message, AppTheme> {
    Row::new()
        .spacing(SPACING_LARGE)
        .align_y(Alignment::Center)
        .push(Text::new(label).size(FONT_SIZE_BODY).width(Length::FillPortion(2)))
        .push(control)
        .into()
}

fn launch_on_startup_row<'a>(language: AppLanguage, launch_on_startup: bool) -> Element<'a, Message, AppTheme> {
    settings_row(
        settings_launch_on_startup(language),
        toggler(launch_on_startup)
            .on_toggle(Message::ToggleLaunchOnStartup)
            .class(TogglerStyle::Standard)
            .into(),
    )
}

fn folders_row<'a>(language: AppLanguage) -> Element<'a, Message, AppTheme> {
    let open_btn = |label: &'static str, path: &std::path::Path| {
        button(Text::new(label).size(FONT_SIZE_BODY))
            .class(ButtonStyle::Standard)
            .on_press(Message::OpenFolder(path.to_path_buf()))
    };
    let (data, logs) = (common::paths::data_dir(), common::paths::log_dir());
    let row = if logs != data {
        Row::new()
            .spacing(SPACING_XLARGE)
            .push(open_btn(settings_open_data_folder(language), data))
            .push(open_btn(settings_open_logs_folder(language), logs))
    } else {
        Row::new().push(open_btn(settings_open_data_and_logs_folder(language), data))
    };

    Container::new(row).width(Length::Fill).center_x(Length::Fill).into()
}

fn carbon_intensity_row<'a>(
    language: AppLanguage,
    carbon_intensity: CarbonIntensity,
    custom_carbon_input: &'a str,
) -> Element<'a, Message, AppTheme> {
    let custom_valid = custom_carbon_input.parse::<f64>().ok().filter(|&v| v > 0.0).is_some();

    let picker = pick_list(
        TranslatedCarbonIntensity::all(language),
        Some(TranslatedCarbonIntensity::new(carbon_intensity, language)),
        |tci| Message::ChangeCarbonIntensity(tci.intensity),
    )
    .width(Length::FillPortion(3))
    .padding(PADDING_MEDIUM);

    let right_col: Element<'_, Message, AppTheme> = if carbon_intensity.is_custom() {
        let input = text_input(custom_carbon_placeholder(language), custom_carbon_input)
            .on_input(Message::CustomCarbonInput)
            .width(Length::Fill)
            .padding(PADDING_MEDIUM);
        let input_row = Row::new()
            .spacing(4)
            .align_y(Alignment::Center)
            .push(input)
            .push(Text::new("g/kWh").size(FONT_SIZE_BODY).class(TextStyle::Muted));
        let mut col = Column::new()
            .width(Length::FillPortion(3))
            .spacing(4)
            .push(picker)
            .push(input_row);
        if !custom_carbon_input.is_empty() && !custom_valid {
            col = col.push(
                Text::new(custom_carbon_invalid(language))
                    .size(FONT_SIZE_BODY)
                    .class(TextStyle::Muted),
            );
        }
        col.into()
    } else {
        picker.into()
    };

    Row::new()
        .spacing(SPACING_LARGE)
        .align_y(Alignment::Center)
        .push(
            Text::new(settings_carbon_intensity(language))
                .size(FONT_SIZE_BODY)
                .width(Length::FillPortion(2)),
        )
        .push(right_col)
        .into()
}

fn electricity_cost_row<'a>(
    language: AppLanguage,
    electricity_cost: ElectricityCost,
    custom_kwh_cost_input: &'a str,
) -> Element<'a, Message, AppTheme> {
    let custom_valid = custom_kwh_cost_input
        .parse::<f64>()
        .ok()
        .filter(|&v| v >= 0.0)
        .is_some();

    let picker = pick_list(
        TranslatedElectricityCost::all(language),
        Some(TranslatedElectricityCost::new(electricity_cost, language)),
        |tec| Message::ChangeElectricityCost(tec.cost),
    )
    .width(Length::FillPortion(3))
    .padding(PADDING_MEDIUM);

    let right_col: Element<'_, Message, AppTheme> = if electricity_cost.is_custom() {
        let input = text_input(custom_kwh_cost_placeholder(language), custom_kwh_cost_input)
            .on_input(Message::CustomKwhCostInput)
            .width(Length::Fill)
            .padding(PADDING_MEDIUM);
        let currency_picker = pick_list(
            Currency::ALL,
            Some(electricity_cost.currency()),
            Message::ChangeCustomCurrency,
        )
        .padding(PADDING_MEDIUM);
        let input_row = Row::new()
            .spacing(4)
            .align_y(Alignment::Center)
            .push(input.width(Length::FillPortion(2)))
            .push(currency_picker.width(Length::FillPortion(2)))
            .push(Text::new("/kWh").size(FONT_SIZE_BODY).class(TextStyle::Muted));
        let mut col = Column::new()
            .width(Length::FillPortion(3))
            .spacing(4)
            .push(picker)
            .push(input_row);
        if !custom_kwh_cost_input.is_empty() && !custom_valid {
            col = col.push(
                Text::new(kwh_cost_invalid(language, electricity_cost.currency_symbol))
                    .size(FONT_SIZE_BODY)
                    .class(TextStyle::Muted),
            );
        }
        col.into()
    } else {
        picker.into()
    };

    Row::new()
        .spacing(SPACING_LARGE)
        .align_y(Alignment::Center)
        .push(
            Text::new(settings_electricity_cost(language))
                .size(FONT_SIZE_BODY)
                .width(Length::FillPortion(2)),
        )
        .push(right_col)
        .into()
}

fn psu_efficiency_row<'a>(
    language: AppLanguage,
    psu_efficiency: PsuEfficiency,
    custom_psu_efficiency_input: &'a str,
) -> Element<'a, Message, AppTheme> {
    let custom_valid = custom_psu_efficiency_input
        .parse::<f64>()
        .ok()
        .filter(|&v| v > 0.0 && v <= 1.0)
        .is_some();

    let picker = pick_list(
        TranslatedPsuEfficiency::all(language),
        Some(TranslatedPsuEfficiency::new(psu_efficiency, language)),
        |tp| Message::ChangePsuEfficiency(tp.efficiency),
    )
    .width(Length::FillPortion(3))
    .padding(PADDING_MEDIUM);

    let right_col: Element<'_, Message, AppTheme> = if psu_efficiency.is_custom() {
        let input = text_input(custom_psu_efficiency_placeholder(language), custom_psu_efficiency_input)
            .on_input(Message::CustomPsuEfficiencyInput)
            .width(Length::Fill)
            .padding(PADDING_MEDIUM);
        let mut col = Column::new()
            .width(Length::FillPortion(3))
            .spacing(4)
            .push(picker)
            .push(input);
        if !custom_psu_efficiency_input.is_empty() && !custom_valid {
            col = col.push(
                Text::new(custom_psu_efficiency_invalid(language))
                    .size(FONT_SIZE_BODY)
                    .class(TextStyle::Muted),
            );
        }
        col.into()
    } else {
        picker.into()
    };

    Row::new()
        .spacing(SPACING_LARGE)
        .align_y(Alignment::Center)
        .push(
            Text::new(settings_psu_efficiency(language))
                .size(FONT_SIZE_BODY)
                .width(Length::FillPortion(2)),
        )
        .push(right_col)
        .into()
}
