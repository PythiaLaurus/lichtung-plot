//! A column of additive, nonnegative contributions. Each endpoint is
//! obtained from the exact prefix, without summing already rounded shares.
use crate::{
    numeric::binary::{signed_ratio, units},
    units::{Converter, Unit},
    Error, Result,
};
use num_bigint::{BigInt, BigUint};
use num_rational::BigRational;

pub(crate) struct Column<'a> {
    prefix: BigInt,
    denominator: BigUint,
    target: Option<&'a Converter>,
    end: f64,
}

impl<'a> Column<'a> {
    pub(crate) fn new(
        fill: bool,
        target: Option<&'a Converter>,
        heights: impl Iterator<Item = f64>,
    ) -> Result<Self> {
        let denominator = if fill {
            let mut sum = BigUint::ZERO;
            for h in heights {
                crate::operation::check()?;
                sum += units(h)?.magnitude();
            }
            sum
        } else {
            BigUint::from(1u8) << 1074
        };
        Ok(Self {
            prefix: BigInt::ZERO,
            denominator,
            target,
            end: 0.,
        })
    }

    pub(crate) fn push(&mut self, height: f64) -> Result<(f64, f64)> {
        let (start, end) = self.push_continuous(height)?;
        if height > 0. && end <= start {
            return Err(Error::Data(
                "positive stack contribution collapses to zero thickness".into(),
            ));
        }
        Ok((start, end))
    }

    pub(crate) fn undefined(&self) -> bool {
        self.denominator.bits() == 0
    }

    // A continuous profile can taper below one ulp of its local baseline.
    // Preserve the exact prefix for subsequent curves, even at that node.
    pub(crate) fn push_continuous(&mut self, height: f64) -> Result<(f64, f64)> {
        crate::operation::check()?;
        let start = self.end;
        if height == 0. {
            return Ok((start, start));
        }
        if height < 0. {
            return Err(Error::Data(
                "stack requires nonnegative contributions".into(),
            ));
        }
        self.prefix += units(height)?;
        self.end = if let Some(target) = self.target {
            target.convert_ratio(&BigRational::new(
                self.prefix.clone(),
                self.denominator.clone().into(),
            ))?
        } else {
            signed_ratio(self.prefix.clone(), self.denominator.clone()).map_err(
                |error| match error {
                    Error::Render(_) => {
                        Error::Data("stack endpoint exceeds finite binary64".into())
                    }
                    _ => error,
                },
            )?
        };
        Ok((start, self.end))
    }
}

pub(crate) fn share_target(target: Option<&Unit>) -> Result<Option<Converter>> {
    let unit = Unit::parse("1")?;
    target
        .filter(|u| !u.same_representation(&unit))
        .map(|u| {
            let converter = unit.converter_to(u)?;
            if !converter.is_affine()
                || converter.convert(0.)? != 0.
                || converter.convert(1.)? <= 0.
            {
                return Err(Error::Data("fill requires a positive ratio unit".into()));
            }
            Ok(converter)
        })
        .transpose()
}
