use std::collections::HashMap;

use common::{DatabaseEntry, ProcessData, TotalData};
use iced::{
    Alignment, Element, Length, Padding,
    alignment::{Horizontal, Vertical},
    widget::{Column, Container, Row, Scrollable, Text, button, pick_list, rule, stack},
};

use crate::{
    components::{helpers::no_data_placeholder, sensor_state::SensorState},
    message::Message,
    styles::{
        button::ButtonStyle,
        container::ContainerStyle,
        picklist::PickListStyle,
        scrollable::ScrollableStyle,
        style_constants::{
            FONT_BOLD, FONT_SIZE_BODY, FONT_SIZE_LARGE, FONT_SIZE_SUBTITLE, FONT_SIZE_TITLE, PADDING_LARGE,
            PADDING_MEDIUM, SPACING_LARGE, SPACING_SMALL, SPACING_XLARGE,
        },
        text::TextStyle,
    },
    themes::AppTheme,
    translations::{
        TranslatedDashboardTimeRange, all_time, current_power_consumption, electricity_bill, emissions,
        format_emissions, format_energy, format_number, na, peak_power, time_range_name, zero_carbon_intensity_warning,
    },
    types::{AppLanguage, CarbonIntensity, DashboardTimeRange, ElectricityCost},
};

/// Dashboard page showing total power, charts, and process summary.
pub struct DashboardPage;

impl DashboardPage {
    pub fn view<'a>(
        &'a self,
        sensors: &'a HashMap<String, SensorState>,
        dashboard_time_range: &'a DashboardTimeRange,
        dashboard_energy_wh: Option<f64>,
        dashboard_peak_power_w: Option<f64>,
        language: AppLanguage,
        carbon_intensity: CarbonIntensity,
        electricity_cost: ElectricityCost,
    ) -> Element<'a, Message, AppTheme> {
        let content = Column::new()
            .spacing(SPACING_XLARGE)
            .padding(Padding::from(PADDING_LARGE))
            .width(Length::Fill)
            .height(Length::Fill)
            .push(self.view_power_summary(
                sensors,
                dashboard_time_range,
                dashboard_energy_wh,
                dashboard_peak_power_w,
                language,
                carbon_intensity,
                electricity_cost,
            ));

        let additional_content = Column::new()
            .spacing(SPACING_XLARGE)
            .padding(Padding::from(PADDING_LARGE))
            .width(Length::Fill)
            .height(Length::Fill)
            .push(self.chart_or_placeholder(sensors, None, TotalData::table_name_static(), 300.0, false, language))
            .push(self.view_process_summary(sensors, language))
            .push(self.view_component_cards(sensors));

        content
            .push(
                Scrollable::new(additional_content)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .class(ScrollableStyle::Standard),
            )
            .into()
    }

    fn view_power_summary<'a>(
        &'a self,
        sensors: &'a HashMap<String, SensorState>,
        dashboard_time_range: &'a DashboardTimeRange,
        dashboard_energy_wh: Option<f64>,
        dashboard_peak_power_w: Option<f64>,
        language: AppLanguage,
        carbon_intensity: CarbonIntensity,
        electricity_cost: ElectricityCost,
    ) -> Element<'a, Message, AppTheme> {
        let raw_power = sensors
            .get(TotalData::table_name_static())
            .and_then(|c| c.get_latest_reading())
            .and_then(|data| data.total_energy())
            .map(|energy| energy.as_watts_for_seconds(1.0))
            .unwrap_or(0.0);
        let power_value = format_number(raw_power, 1, language);

        let main = Column::new()
            .width(Length::FillPortion(1))
            .spacing(SPACING_SMALL)
            .align_x(Alignment::Center)
            .push(
                Text::new(current_power_consumption(language))
                    .size(FONT_SIZE_SUBTITLE)
                    .font(FONT_BOLD)
                    .class(TextStyle::Subtitle),
            )
            .push(
                Row::new()
                    .align_y(Alignment::End)
                    .spacing(4)
                    .push(
                        Text::new(power_value)
                            .size(FONT_SIZE_LARGE)
                            .font(FONT_BOLD)
                            .class(TextStyle::Primary),
                    )
                    .push(Text::new("W").size(FONT_SIZE_TITLE).class(TextStyle::Muted)),
            );

        let (energy_val, energy_unit, emissions_val, emissions_unit, bill_val) =
            if let Some(total_energy_wh) = dashboard_energy_wh {
                let carbon_grams = wh_to_co2_grams(total_energy_wh, carbon_intensity.g_per_kwh);
                let bill = (total_energy_wh / 1000.0) * electricity_cost.price_per_kwh;
                let (energy_val, energy_unit) = format_energy(total_energy_wh, language);
                let (emissions_val, emissions_unit) = format_emissions(carbon_grams, language);
                (
                    energy_val,
                    energy_unit,
                    emissions_val,
                    emissions_unit,
                    format_number(bill.max(0.0), 2, language),
                )
            } else {
                (
                    na(language).to_string(),
                    "",
                    na(language).to_string(),
                    "",
                    na(language).to_string(),
                )
            };
        let energy_label = match dashboard_time_range.time_range() {
            Some(range) => time_range_name(language, &range),
            None => all_time(language),
        };
        let range_selector = pick_list(
            TranslatedDashboardTimeRange::options(language),
            Some(TranslatedDashboardTimeRange::new(
                dashboard_time_range.clone(),
                language,
            )),
            |translated: TranslatedDashboardTimeRange| Message::ChangeDashboardTimeRange(translated.range),
        )
        .class(PickListStyle::TimeRange)
        .menu_class(PickListStyle::TimeRange);

        let help_button = button(Text::new("?").size(FONT_SIZE_BODY).font(FONT_BOLD))
            .class(ButtonStyle::InfoHelp)
            .on_press(Message::OpenInfoModal("carbon_emissions".to_string()))
            .padding(Padding::from([2, 8]));

        let mut metrics_left = Column::new()
            .spacing(SPACING_SMALL)
            .align_x(Alignment::Center)
            .push(
                Row::new()
                    .push(metric_tile(energy_label, energy_val, energy_unit, TextStyle::Secondary))
                    // space for help button alignment
                    .push(Text::new(" ").size(FONT_SIZE_BODY).width(Length::Fixed(24.0))),
            )
            .push(
                Row::new()
                    .push(metric_tile(
                        emissions(language),
                        emissions_val,
                        emissions_unit,
                        TextStyle::Tertiary,
                    ))
                    .align_y(Alignment::Center)
                    .push(help_button),
            );

        if carbon_intensity.g_per_kwh == 0.0 {
            metrics_left = metrics_left.push(
                Text::new(zero_carbon_intensity_warning(language))
                    .size(FONT_SIZE_BODY)
                    .align_x(Alignment::Center)
                    .class(TextStyle::Tertiary),
            );
        }

        let bill_col = Column::new()
            .spacing(SPACING_SMALL)
            .align_x(Alignment::Center)
            .push(metric_tile(
                electricity_bill(language),
                bill_val,
                electricity_cost.currency_symbol,
                TextStyle::Primary,
            ))
            .push(metric_tile(
                peak_power(language),
                dashboard_peak_power_w
                    .map(|watts| format_number(watts, 1, language))
                    .unwrap_or_else(|| na(language).to_string()),
                if dashboard_peak_power_w.is_some() { "W" } else { "" },
                TextStyle::Secondary,
            ));

        let metrics = Row::new()
            .width(Length::FillPortion(1))
            .align_y(Alignment::Center)
            .spacing(SPACING_SMALL)
            .push(metrics_left.width(Length::FillPortion(1)))
            .push(bill_col.width(Length::FillPortion(1)));

        let side = stack![
            metrics.width(Length::FillPortion(1)),
            Container::new(range_selector)
                .width(Length::FillPortion(1))
                .align_x(Horizontal::Right)
        ]
        .width(Length::FillPortion(1));

        let content = Row::new()
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .push(main)
            .push(rule::vertical(1))
            .push(side);

        Container::new(content)
            .width(Length::Fill)
            .height(Length::Shrink)
            .padding(Padding::from(PADDING_MEDIUM))
            .class(ContainerStyle::PowerCard)
            .into()
    }

    fn view_process_summary<'a>(
        &'a self,
        sensors: &'a HashMap<String, SensorState>,
        language: AppLanguage,
    ) -> Element<'a, Message, AppTheme> {
        let process_data = sensors.get(ProcessData::table_name_static());

        if let Some(process_card) = process_data.and_then(|p| Some(p.sensor_visual_card(None, 300.0, false))) {
            process_card
        } else {
            no_data_placeholder(language)
        }
    }

    fn view_component_cards<'a>(&'a self, sensors: &'a HashMap<String, SensorState>) -> Element<'a, Message, AppTheme> {
        let mut column = Column::new().spacing(SPACING_LARGE).width(Length::Fill);

        let mut sensors: Vec<(&String, &SensorState)> = sensors
            .iter()
            .filter(|(table_name, _)| {
                *table_name != TotalData::table_name_static() && *table_name != ProcessData::table_name_static()
            })
            .collect();

        fn priority(name: &str) -> usize {
            let lower = name.to_lowercase();
            if lower.contains("cpu") {
                0
            } else if lower.contains("gpu") {
                1
            } else if lower.contains("ram") {
                2
            } else if lower.contains("disk") {
                3
            } else if lower.contains("network") {
                4
            } else {
                5
            }
        }

        sensors.sort_by_key(|(name, _)| (priority(name.as_str()), *name));

        let mut row = Row::new().spacing(SPACING_LARGE).width(Length::Fill);
        let mut items_in_row = 0usize;

        for (i, (_, sensor)) in sensors.into_iter().enumerate() {
            let card = sensor.sensor_visual_card(None, 200.0, true);

            row = row.push(card);
            items_in_row += 1;

            if i % 2 == 1 {
                column = column.push(row);
                row = Row::new().spacing(SPACING_LARGE).width(Length::Fill);
                items_in_row = 0;
            }
        }

        if items_in_row % 2 == 1 {
            row = row.push(Row::new().spacing(SPACING_LARGE).width(Length::Fill));
        }

        if items_in_row > 0 {
            column = column.push(row);
        }

        Container::new(column)
            .width(Length::Fill)
            .padding(Padding::from(PADDING_LARGE))
            .class(ContainerStyle::Card)
            .into()
    }

    fn chart_or_placeholder<'a>(
        &'a self,
        sensors: &'a HashMap<String, SensorState>,
        title: Option<&'static str>,
        table_name: &str,
        height: f32,
        show_usage: bool,
        language: AppLanguage,
    ) -> Element<'a, Message, AppTheme> {
        sensors
            .get(table_name)
            .map(|c| c.sensor_visual_card(title, height, show_usage))
            .unwrap_or_else(|| no_data_placeholder(language))
    }
}

fn metric_tile<'a>(
    label: &'a str,
    value: String,
    unit: &'a str,
    value_style: TextStyle,
) -> Element<'a, Message, AppTheme> {
    let value_row = Row::new()
        .spacing(4)
        .align_y(Alignment::End)
        .push(
            Text::new(value)
                .size(FONT_SIZE_SUBTITLE)
                .font(FONT_BOLD)
                .class(value_style),
        )
        .push(Text::new(unit).size(FONT_SIZE_BODY).class(TextStyle::Muted));

    Container::new(
        Column::new()
            .padding(Padding::from(PADDING_MEDIUM))
            .spacing(2)
            .align_x(Alignment::Center)
            .push(
                Text::new(label)
                    .size(FONT_SIZE_BODY)
                    .font(FONT_BOLD)
                    .class(TextStyle::Subtitle),
            )
            .push(value_row),
    )
    .width(Length::Fill)
    .align_x(Horizontal::Center)
    .align_y(Vertical::Center)
    .into()
}

fn wh_to_co2_grams(energy_wh: f64, intensity_g_per_kwh: f64) -> f64 {
    (energy_wh / 1000.0) * intensity_g_per_kwh
}
