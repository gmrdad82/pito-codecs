use std::sync::Arc;

use super::Hvcc;
use crate::media::{Error, Result};
use crate::syntax::bits::unescape_rbsp;
use crate::syntax::error::Error as Syntax;
use crate::syntax::hevc::params::{Pps, Sps};
use crate::syntax::hevc::slice::{NalHeader, SliceHeader};

pub fn slice_qps(hvcc: &[u8], sample: &[u8]) -> Result<Vec<i32>> {
    let config = Hvcc::parse(hvcc)?;
    let fail = |e: Syntax| e.media("hevc");
    let mut spss: Vec<Arc<Sps>> = Vec::new();
    let mut ppss: Vec<Arc<Pps>> = Vec::new();
    for nal in &config.sps {
        spss.push(Arc::new(
            Sps::parse(&unescape_rbsp(nal.get(2..).unwrap_or_default())).map_err(fail)?,
        ));
    }
    for nal in &config.pps {
        ppss.push(Arc::new(
            Pps::parse(&unescape_rbsp(nal.get(2..).unwrap_or_default())).map_err(fail)?,
        ));
    }
    let size = config.nal_length_size;
    let mut qps = Vec::new();
    let mut prev: Option<SliceHeader> = None;
    let mut pos = 0;
    while pos + size <= sample.len() {
        let len = sample[pos..pos + size]
            .iter()
            .fold(0usize, |n, b| (n << 8) | usize::from(*b));
        pos += size;
        let nal = sample
            .get(pos..pos + len)
            .ok_or_else(|| Error::Invalid("a NAL unit runs past its sample".to_string()))?;
        pos += len;
        let hdr = NalHeader::parse(nal).map_err(fail)?;
        if !matches!(hdr.nal_type, 0..=9 | 16..=21) {
            continue;
        }
        let rbsp = unescape_rbsp(&nal[2..]);
        let (sh, pps, _) = SliceHeader::parse(
            &rbsp,
            hdr,
            |id| {
                let pps = ppss
                    .iter()
                    .find(|p| p.id == id)
                    .ok_or_else(|| Syntax::MissingParameterSet(format!("PPS {id}")))?;
                let sps = spss
                    .iter()
                    .find(|s| s.id == pps.sps_id)
                    .ok_or_else(|| Syntax::MissingParameterSet(format!("SPS {}", pps.sps_id)))?;
                Ok((pps.clone(), sps.clone()))
            },
            prev.as_ref(),
        )
        .map_err(fail)?;
        qps.push(pps.init_qp + sh.qp_delta);
        if !sh.dependent {
            prev = Some(sh);
        }
    }
    Ok(qps)
}
