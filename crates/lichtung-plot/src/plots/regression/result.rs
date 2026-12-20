//! The owning values of a simple OLS scientific preparation.

use std::sync::Arc;

use crate::{
    data::{
        AxisValues, Bounds, DataComponentInfo, DataDomainInfo, DataDomainRef, DataPayload,
        DataRole, ExactInteger, MemberAddress, RawKey, SourceMembers, SourceRows,
    },
    elements::{ElementRef, LayerSlot},
    layout::PanelPath,
    stats::{
        results::{nullable_column, numeric_column, ResultDomains},
        FitField, StatResult,
    },
    BooleanValues, NumericValues, Result,
};

/// Actual scientific model declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Fit {
    /// Simple ordinary least squares with an intercept.
    Ols,
}

impl Fit {
    /// The native simple least-squares model.
    pub const fn ols() -> Self {
        Self::Ols
    }
}

/// Original response representation of a fitted model.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum FitResponse {
    /// Original numeric response.
    Numeric(NumericValues),
}

/// Coefficients in the effective predictor/response space.
#[derive(Debug, Clone)]
pub struct FitCoefficients {
    keys: Arc<[RawKey]>,
    values: NumericValues,
    intercept_unit: Option<crate::units::Unit>,
    slope_unit: Option<crate::units::Unit>,
}

impl FitCoefficients {
    /// Ordered intercept and predictor term identities.
    pub fn keys(&self) -> &[RawKey] {
        &self.keys
    }
    /// Unit of the response at zero of the effective predictor.
    pub fn intercept_unit(&self) -> Option<&crate::units::Unit> {
        self.intercept_unit.as_ref()
    }
    /// Response difference per predictor difference, when both are known.
    pub fn slope_unit(&self) -> Option<&crate::units::Unit> {
        self.slope_unit.as_ref()
    }
    /// Actual fitted coefficients in the same order. The two terms have
    /// separate units, so the combined vector has no single unit.
    pub fn values(&self) -> &NumericValues {
        &self.values
    }
}

/// Model parameters derived by the actual fit.
#[derive(Debug, Clone)]
pub struct FitParameters {
    coefficients: FitCoefficients,
}

impl FitParameters {
    /// Coefficients when the selected model has them.
    pub fn get_coefficients(&self) -> Option<&FitCoefficients> {
        Some(&self.coefficients)
    }
}

/// Owning original observation domain, including non-participating records.
#[derive(Debug, Clone)]
pub struct FitObservationRows {
    original_x: AxisValues,
    original_y: FitResponse,
    used: BooleanValues,
    fitted: NumericValues,
    residual: NumericValues,
    original_slots: Arc<[usize]>,
    source_rows: Option<SourceRows>,
    domains: ResultDomains,
}

impl FitObservationRows {
    /// Original predictor values in logical source order.
    pub fn original_x(&self) -> &AxisValues {
        &self.original_x
    }
    /// Original response, retaining its actual validity.
    pub fn original_y(&self) -> &FitResponse {
        &self.original_y
    }
    /// Whether each original record participated in training.
    pub fn used(&self) -> &BooleanValues {
        &self.used
    }
    /// Actual fitted values on participating observations.
    pub fn fitted(&self) -> &NumericValues {
        &self.fitted
    }
    /// Actual response residuals on participating observations.
    pub fn residual(&self) -> &NumericValues {
        &self.residual
    }
    /// Original bound logical slots, before filtering or faceting.
    pub fn original_slots(&self) -> &[usize] {
        &self.original_slots
    }
    /// Original supplied IDs when explicitly present.
    pub fn source_rows(&self) -> Option<&SourceRows> {
        self.source_rows.as_ref()
    }
    /// Original paired-variable relations in this observation domain.
    pub fn members(&self) -> &[Option<SourceMembers>] {
        self.domains
            .relation(self.domains.infos()[0].reference())
            .expect("actual observation domain")
    }
}

/// Actual prediction grid and its optional mean-response bounds.
#[derive(Debug, Clone)]
pub struct FitPredictionRows {
    x: AxisValues,
    fitted: NumericValues,
    bounds: Option<Bounds>,
    fields: StatResult,
}

impl FitPredictionRows {
    /// Actual prediction coordinates on the effective predictor axis.
    pub fn x(&self) -> &AxisValues {
        &self.x
    }
    /// Actual responses on the prediction grid.
    pub fn fitted(&self) -> &NumericValues {
        &self.fitted
    }
    /// Actual optional interval endpoints, without generating new predictions.
    pub fn bounds(&self) -> Option<&Bounds> {
        self.bounds.as_ref()
    }
    /// Original training members of the actual prediction domain.
    pub fn members(&self) -> &[Option<SourceMembers>] {
        self.fields
            .get_members(FitField::X)
            .expect("actual prediction domain")
    }
}

/// Diagnostics available from the fitted simple OLS model.
#[derive(Debug, Clone)]
pub struct FitDiagnostics {
    rank: usize,
    df: ExactInteger,
    r_squared: Option<f64>,
    rss: Option<f64>,
    rss_unit: Option<crate::units::Unit>,
    leverage: NumericValues,
}

impl FitDiagnostics {
    /// Actual design rank.
    pub fn rank(&self) -> Option<usize> {
        Some(self.rank)
    }
    /// Exact residual degrees of freedom.
    pub fn df(&self) -> Option<&ExactInteger> {
        Some(&self.df)
    }
    /// Coefficient of determination, or `None` when all participating
    /// responses are equal and the total sum of squares is zero.
    pub fn r_squared(&self) -> Option<f64> {
        self.r_squared
    }
    /// Squared response difference unit of the residual sum of squares.
    pub fn residual_sum_squares_unit(&self) -> Option<&crate::units::Unit> {
        self.rss_unit.as_ref()
    }
    /// Residual sum of squares, when representable in the effective response space.
    pub fn residual_sum_squares(&self) -> Option<f64> {
        self.rss
    }
    /// Actual leverage values on participating training observations.
    pub fn get_leverage(&self) -> Option<&NumericValues> {
        Some(&self.leverage)
    }
}

/// The actual model values for one panel and training group.
#[derive(Debug, Clone)]
pub struct FitGroupResult {
    owner: ElementRef,
    observations: FitObservationRows,
    predictions: FitPredictionRows,
    parameters: FitParameters,
    diagnostics: FitDiagnostics,
}

impl FitGroupResult {
    /// Actual scientific panel.
    pub fn panel(&self) -> &PanelPath {
        self.owner.panel()
    }
    /// Actual declaring layer.
    pub fn layer_slot(&self) -> LayerSlot {
        self.owner
            .layer_slot()
            .expect("fit results have a scientific layer")
    }
    /// Actual group key, absent for the current ungrouped OLS model.
    pub const fn group_key(&self) -> Option<&crate::data::GroupKey> {
        None
    }
    /// Original observation domain.
    pub fn observations(&self) -> &FitObservationRows {
        &self.observations
    }
    /// Actual independent prediction domain.
    pub fn predictions(&self) -> &FitPredictionRows {
        &self.predictions
    }
    /// Actual fitted parameters.
    pub fn parameters(&self) -> &FitParameters {
        &self.parameters
    }
    /// Actual available diagnostics.
    pub fn diagnostics(&self) -> &FitDiagnostics {
        &self.diagnostics
    }
}

/// A complete owning native fit from one scientific preparation.
#[derive(Debug, Clone)]
pub struct FitResult {
    groups: Arc<[FitGroupResult]>,
    domains: ResultDomains,
}

impl FitResult {
    /// Model used in this preparation.
    pub const fn get_model(&self) -> Fit {
        Fit::Ols
    }
    /// Actual training groups.
    pub fn groups(&self) -> &[FitGroupResult] {
        &self.groups
    }
    /// Shared actual prediction fields, not a second fit.
    pub fn stat_fields(&self) -> &StatResult {
        &self.groups[0].predictions.fields
    }
    /// Actual observation and prediction domains.
    pub fn domains(&self) -> &[DataDomainInfo] {
        self.domains.infos()
    }
    /// Read a member of an actual result domain.
    pub fn members_in(
        &self,
        domain: &DataDomainRef,
        address: impl Into<MemberAddress>,
    ) -> Result<Option<SourceMembers>> {
        self.domains.members_in(domain, &address.into())
    }
    /// Read a member when the result has a single actual domain.
    pub fn members(&self, address: impl Into<MemberAddress>) -> Result<Option<SourceMembers>> {
        self.domains.members(&address.into())
    }
}

fn finite(value: f64) -> Option<f64> {
    value.is_finite().then_some(value)
}

impl super::PreparedRegression {
    fn result_observations(
        &self,
        source: &crate::builder::PlotDescription,
        data: crate::data::PlotData<'_, '_>,
        owner: &ElementRef,
        x: &crate::data::DataValue,
        y: &crate::data::DataValue,
    ) -> Result<(FitObservationRows, NumericValues)> {
        let capture = self.capture.as_ref().expect("actual captured fit");
        let raw_x = x.numeric()?;
        let raw_y = y.numeric()?;
        let mut original_slots = crate::data::source::collect_source(
            (0..data.height()).map(|row| Ok(data.row_index(row))),
        )?;
        let training = [x, y];
        let observations_members = crate::data::source::collect_source(
            original_slots
                .iter()
                .map(|&slot| Ok(Some(SourceMembers::from_slots(&training, [slot])?))),
        )?;
        let source_rows = source
            .source_row_map()
            .map(|rows| rows.select(&original_slots))
            .transpose()?;

        // The admitted OLS rows are retained in source order. The native fit's
        // observation values come from its original residual pass.
        let mut used_values = Vec::new();
        let mut fitted_values = Vec::new();
        let mut residual_values = Vec::new();
        let mut leverage_values = Vec::new();
        for values in [
            &mut fitted_values,
            &mut residual_values,
            &mut leverage_values,
        ] {
            crate::data::source::reserve_source(values, original_slots.len())?;
        }
        crate::data::source::reserve_source(&mut used_values, original_slots.len())?;
        for &slot in &original_slots {
            crate::operation::check()?;
            let index = self
                .alphas
                .binary_search_by_key(&slot, |alpha| alpha.slot)
                .ok();
            let observation =
                index.map(|at| &capture.fit.observations().expect("actual diagnostics")[at]);
            used_values.push(index.is_some());
            fitted_values.push(observation.and_then(|value| finite(value.fitted)));
            residual_values.push(observation.and_then(|value| finite(value.residual)));
            leverage_values.push(observation.and_then(|value| finite(value.leverage)));
        }
        crate::operation::check()?;
        let used = BooleanValues::new("used", used_values);
        let fitted = capture
            .units
            .response(nullable_column("fitted", fitted_values.into_iter())?)?;
        let residual = capture
            .units
            .residual(nullable_column("residual", residual_values.into_iter())?)?;
        let leverage = nullable_column("leverage", leverage_values.into_iter())?;
        // Own the same original values, including present NaN and null.
        let original_x = source.original_samples(0, &raw_x).select(&original_slots)?;
        let original_y = source.original_samples(1, &raw_y).select(&original_slots)?;
        for slot in &mut original_slots {
            *slot = source.observation_slot(*slot);
        }
        let mut domains = ResultDomains::default();
        let components = crate::data::source::collect_source(
            [
                ("original_x", DataPayload::Numeric(original_x.clone())),
                ("original_y", DataPayload::Numeric(original_y.clone())),
                ("used", DataPayload::Boolean(used.clone())),
                ("fitted", DataPayload::Numeric(fitted.clone())),
                ("residual", DataPayload::Numeric(residual.clone())),
                ("leverage", DataPayload::Numeric(leverage.clone())),
            ]
            .into_iter()
            .map(|(name, values)| {
                DataComponentInfo::scientific_with_members(name, &values, &observations_members)
            }),
        )?;
        domains.push_info(
            DataDomainInfo::bound(
                DataDomainRef::scientific(owner, None),
                original_slots.len(),
                source_rows.as_ref(),
                components,
            ),
            observations_members,
        )?;
        Ok((
            FitObservationRows {
                original_x: AxisValues::Numeric(original_x),
                original_y: FitResponse::Numeric(original_y),
                used,
                fitted,
                residual,
                original_slots: original_slots.into(),
                source_rows,
                domains,
            },
            leverage,
        ))
    }

    fn result_predictions(
        &self,
        owner: &ElementRef,
        predictor_name: &str,
        all_members: &SourceMembers,
    ) -> Result<FitPredictionRows> {
        let capture = self.capture.as_ref().expect("actual captured fit");
        let (predict_x, predicted, bounds) = if let Some(values) = &self.band_values {
            (
                numeric_column(predictor_name, values.iter().map(|v| v.0))?,
                numeric_column("fitted", capture.predicted.iter().copied())?,
                Some(Bounds::new(
                    numeric_column("lower", values.iter().map(|v| v.1))?,
                    numeric_column("upper", values.iter().map(|v| v.2))?,
                )),
            )
        } else {
            (
                numeric_column(predictor_name, self.fit_line.iter().map(|v| v.0))?,
                numeric_column("fitted", self.fit_line.iter().map(|v| v.1))?,
                None,
            )
        };
        let predict_x = capture.units.predictor_field(predict_x);
        let predicted = capture.units.response_field(predicted);
        let bounds = bounds.map(|bounds| {
            Bounds::new(
                capture.units.response_field(bounds.lower),
                capture.units.response_field(bounds.upper),
            )
        });
        let mut columns = vec![
            (FitField::X.into(), DataPayload::Numeric(predict_x.clone())),
            (
                FitField::Fitted.into(),
                DataPayload::Numeric(predicted.clone()),
            ),
        ];
        if let Some(bounds) = &bounds {
            crate::data::source::reserve_source(&mut columns, 2)?;
            columns.push((
                FitField::Lower.into(),
                DataPayload::Numeric(bounds.lower().clone()),
            ));
            columns.push((
                FitField::Upper.into(),
                DataPayload::Numeric(bounds.upper().clone()),
            ));
        }
        let relations = crate::data::source::collect_source(
            (0..predict_x.len()).map(|_| Ok(Some(all_members.clone()))),
        )?;
        let fields = StatResult::single_domain(owner, None, columns, relations)?;
        Ok(FitPredictionRows {
            x: AxisValues::Numeric(predict_x),
            fitted: predicted,
            bounds,
            fields,
        })
    }

    pub(crate) fn scientific_result(
        &self,
        source: &crate::builder::PlotDescription,
        data: crate::data::PlotData<'_, '_>,
        owner: &ElementRef,
    ) -> Result<FitResult> {
        let capture = self.capture.as_ref().expect("actual fitted result capture");
        let originals = source.primary_layer_data(&owner.declaration());
        let x = crate::data::select_value(&originals, DataRole::X.into())?;
        let y = crate::data::select_value(&originals, DataRole::Y.into())?;
        let raw_x = x.numeric()?;
        let (observations, leverage) = self.result_observations(source, data, owner, &x, &y)?;
        let all_members =
            SourceMembers::from_slots(&[&x, &y], self.alphas.iter().map(|alpha| alpha.slot))?;
        let predictions = self.result_predictions(owner, raw_x.name(), &all_members)?;
        let mut domains = observations.domains.clone();
        domains.extend(predictions.fields.result_domains())?;
        let (intercept, slope, r_squared) = capture.fit.coefficients();
        let (intercept, slope) = capture.units.coefficients(intercept, slope)?;
        let coefficients = FitCoefficients {
            keys: Arc::from([RawKey::from("intercept"), RawKey::from("slope")]),
            values: numeric_column("coefficient", [intercept, slope].into_iter())?,
            intercept_unit: capture.units.y.clone(),
            slope_unit: capture.units.slope_unit()?,
        };
        let terms = crate::data::RawKeyValues::new("term", coefficients.keys.iter().cloned())?;
        let coefficient_components = vec![
            DataComponentInfo::scientific("keys", &DataPayload::RawKeys(terms.clone()))?,
            DataComponentInfo::scientific(
                "values",
                &DataPayload::Numeric(coefficients.values.clone()),
            )?,
        ];
        let info = DataDomainInfo::bound(
            DataDomainRef::scientific(owner, None),
            terms.len(),
            None,
            coefficient_components,
        )
        .with_keys(&terms);
        domains.push_info(
            info,
            crate::data::source::collect_source(
                (0..terms.len()).map(|_| Ok(Some(all_members.clone()))),
            )?,
        )?;
        let diagnostics = FitDiagnostics {
            rank: 2,
            df: ExactInteger::from(self.alphas.len() - 2),
            r_squared,
            rss: capture.units.rss(capture.fit.residual_sum_squares())?,
            rss_unit: capture.units.rss_unit()?,
            leverage,
        };
        let group = FitGroupResult {
            owner: owner.clone(),
            observations,
            predictions,
            parameters: FitParameters { coefficients },
            diagnostics,
        };
        Ok(FitResult {
            groups: Arc::from([group]),
            domains,
        })
    }
}

crate::orchestrator::science::stat_result_api!(Regression, FitResult, |source, data, layer| {
    super::PreparedRegression::new(source, data)?
        .0
        .scientific_result(source, data, layer)
});
