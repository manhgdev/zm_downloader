//! Cloudflare in front of `player.vimeo.com` admits only real browser TLS
//! handshakes; rustls, OpenSSL and LibreSSL clients get a Turnstile page.
//! The macOS URL loading system shares Safari's TLS stack, so the public
//! embed page can be read through it. Callers restrict this to that host.
use crate::net::{JSON_LIMIT, Result};
use block2::RcBlock;
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSString, NSURL,
    NSURLResponse, NSURLSession, NSURLSessionConfiguration,
};
use std::{sync::mpsc, time::Duration};

const SAFARI_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Safari/605.1.15";

pub(super) struct Page {
    pub status: u16,
    pub final_url: String,
    pub body: Vec<u8>,
}

/// One anonymous GET in an ephemeral session: no cookies, disk cache or system proxy.
pub(super) fn get(url: &str, headers: &[(&str, &str)], timeout: Duration) -> Result<Page> {
    let target = NSURL::URLWithString(&NSString::from_str(url)).ok_or("URL")?;
    let config = NSURLSessionConfiguration::ephemeralSessionConfiguration();
    config.setHTTPShouldSetCookies(false);
    config.setTimeoutIntervalForRequest(timeout.as_secs_f64());
    // SAFETY: an empty proxy dictionary is a valid configuration value.
    unsafe { config.setConnectionProxyDictionary(Some(&NSDictionary::new())) };
    let session = NSURLSession::sessionWithConfiguration(&config);
    let request = NSMutableURLRequest::requestWithURL(&target);
    request.setTimeoutInterval(timeout.as_secs_f64());
    for (name, value) in [("User-Agent", SAFARI_UA)]
        .into_iter()
        .chain(headers.iter().copied())
    {
        request.setValue_forHTTPHeaderField(
            Some(&NSString::from_str(value)),
            &NSString::from_str(name),
        );
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let done = RcBlock::new(
        move |data: *mut NSData, response: *mut NSURLResponse, error: *mut NSError| {
            // SAFETY: Foundation passes either null or valid objects that live
            // for the duration of the completion handler.
            let (data, response) = unsafe { (data.as_ref(), response.as_ref()) };
            let page = (|| {
                if !error.is_null() {
                    return Err("NET");
                }
                let response = response.ok_or("NET")?;
                let http = response.downcast_ref::<NSHTTPURLResponse>().ok_or("NET")?;
                let body = data.map(NSData::to_vec).unwrap_or_default();
                if body.len() > JSON_LIMIT {
                    return Err("LIMIT");
                }
                Ok(Page {
                    status: u16::try_from(http.statusCode()).map_err(|_| "HTTP")?,
                    final_url: response
                        .URL()
                        .and_then(|u| u.absoluteString())
                        .ok_or("URL")?
                        .to_string(),
                    body,
                })
            })();
            let _ = tx.try_send(page);
        },
    );
    // SAFETY: the handler only touches a Send channel, so it may run on
    // Foundation's delegate queue.
    let task = unsafe { session.dataTaskWithRequest_completionHandler(&request, &done) };
    task.resume();
    let page = rx.recv_timeout(timeout + Duration::from_secs(2));
    session.invalidateAndCancel();
    page.map_err(|_| "TIMEOUT")?
}
