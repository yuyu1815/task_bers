//! One ephemeral NSURLSession per hop. Never accept a redirect automatically:
//! inspect the target first and build a fresh request with no inherited headers.
use super::{
    Result,
    policy::{CURRENT, RELEASES, SUM_LIMIT, Version, ZIP_LIMIT, allowed_url, checksum},
};
use crate::mac::ns;
use block2::DynBlock;
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send, rc::Retained, runtime::ProtocolObject,
};
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSObject, NSObjectProtocol, NSURL,
    NSURLRequest, NSURLResponse, NSURLSession, NSURLSessionConfiguration, NSURLSessionDataDelegate,
    NSURLSessionDataTask, NSURLSessionDelegate, NSURLSessionResponseDisposition as Disposition,
    NSURLSessionTask, NSURLSessionTaskDelegate,
};
use std::{
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

const NETWORK: &str = "GitHub に接続できません。通信環境を確認してください";
const REDIRECT: &str = "許可されていない転送先です";
const RESPONSE: &str = "GitHub から更新ファイルを取得できません";
const TOO_LARGE: &str = "ダウンロードが上限を超えています";
const CANCELLED: &str = "更新の確認を中止しました";

enum Reply {
    Redirect(String),
    Bytes(Vec<u8>),
}

fn allowed_target(url: Option<Retained<NSURL>>) -> Result<String> {
    url.and_then(|u| u.absoluteString())
        .map(|s| s.to_string())
        .filter(|s| allowed_url(s))
        .ok_or(REDIRECT)
}

struct Transfer {
    limit: usize,
    bytes: Mutex<Option<Vec<u8>>>,
    send: Sender<Result<Reply>>,
}
impl Transfer {
    fn finish(&self, value: Result<Reply>) {
        let _ = self.send.send(value);
    }
    fn response(&self, status: isize, length: i64) -> Result<()> {
        if status != 200 || self.limit == 0 {
            return Err(RESPONSE);
        }
        if length > self.limit as i64 {
            return Err(TOO_LARGE);
        }
        *self.bytes.lock().unwrap() = Some(Vec::new());
        Ok(())
    }
    fn append(&self, chunk: &[u8]) -> Result<()> {
        let mut bytes = self.bytes.lock().unwrap();
        let bytes = bytes.as_mut().ok_or(RESPONSE)?;
        if chunk.len() > self.limit - bytes.len() {
            return Err(TOO_LARGE);
        }
        bytes.extend_from_slice(chunk);
        Ok(())
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "TenBarUpdateDelegate"]
    #[ivars = Transfer]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl NSURLSessionDelegate for Delegate {}
    unsafe impl NSURLSessionTaskDelegate for Delegate {
        #[unsafe(method(URLSession:task:willPerformHTTPRedirection:newRequest:completionHandler:))]
        fn redirect(
            &self,
            _: &NSURLSession,
            _: &NSURLSessionTask,
            _: &NSHTTPURLResponse,
            request: &NSURLRequest,
            complete: &DynBlock<dyn Fn(*mut NSURLRequest)>,
        ) {
            self.ivars()
                .finish(allowed_target(request.URL()).map(Reply::Redirect));
            complete.call((ptr::null_mut(),));
        }

        #[unsafe(method(URLSession:task:didCompleteWithError:))]
        fn done(&self, _: &NSURLSession, _: &NSURLSessionTask, error: Option<&NSError>) {
            let result = if error.is_some() {
                Err(NETWORK)
            } else {
                self.ivars()
                    .bytes
                    .lock()
                    .unwrap()
                    .take()
                    .map(Reply::Bytes)
                    .ok_or(RESPONSE)
            };
            self.ivars().finish(result);
        }
    }
    unsafe impl NSURLSessionDataDelegate for Delegate {
        #[unsafe(method(URLSession:dataTask:didReceiveResponse:completionHandler:))]
        fn response(
            &self,
            _: &NSURLSession,
            _: &NSURLSessionDataTask,
            response: &NSURLResponse,
            complete: &DynBlock<dyn Fn(Disposition)>,
        ) {
            let result = response
                .downcast_ref::<NSHTTPURLResponse>()
                .ok_or(RESPONSE)
                .and_then(|http| {
                    allowed_target(http.URL())?;
                    self.ivars()
                        .response(http.statusCode(), http.expectedContentLength())
                });
            if let Err(reason) = result {
                self.ivars().finish(Err(reason));
                complete.call((Disposition::Cancel,));
            } else {
                complete.call((Disposition::Allow,));
            }
        }

        #[unsafe(method(URLSession:dataTask:didReceiveData:))]
        fn receive(&self, _: &NSURLSession, task: &NSURLSessionDataTask, data: &NSData) {
            // NSURLSession's immutable chunk is borrowed only for this callback.
            if let Err(reason) = self.ivars().append(unsafe { data.as_bytes_unchecked() }) {
                self.ivars().finish(Err(reason));
                task.cancel();
            }
        }
    }
);

fn request(target: &str) -> Result<Retained<NSMutableURLRequest>> {
    if !allowed_url(target) {
        return Err(REDIRECT);
    }
    let url = NSURL::URLWithString(&ns(target)).ok_or(REDIRECT)?;
    let request = NSMutableURLRequest::requestWithURL(&url);
    request.setHTTPShouldHandleCookies(false);
    request.setValue_forHTTPHeaderField(Some(&ns(&format!("TenBar/{CURRENT}"))), &ns("User-Agent"));
    request.setValue_forHTTPHeaderField(Some(&ns("*")), &ns("Accept-Language"));
    request.setValue_forHTTPHeaderField(Some(&ns("identity")), &ns("Accept-Encoding"));
    Ok(request)
}

fn session(
    limit: usize,
    send: Sender<Result<Reply>>,
) -> (Retained<NSURLSession>, Retained<Delegate>) {
    let delegate = Delegate::alloc().set_ivars(Transfer {
        limit,
        bytes: Mutex::new(None),
        send,
    });
    let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
    let config = NSURLSessionConfiguration::ephemeralSessionConfiguration();
    config.setHTTPShouldSetCookies(false);
    config.setHTTPCookieStorage(None);
    config.setURLCredentialStorage(None);
    config.setURLCache(None);
    config.setTimeoutIntervalForRequest(30.);
    config.setTimeoutIntervalForResource(180.);
    // nil queue gives this session its own serial delegate queue.
    let session = unsafe {
        NSURLSession::sessionWithConfiguration_delegate_delegateQueue(
            &config,
            Some(ProtocolObject::from_ref(&*delegate)),
            None,
        )
    };
    (session, delegate)
}

fn hop(target: &str, limit: usize, cancel: &AtomicBool) -> Result<Reply> {
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED);
    }
    let request = request(target)?;
    let (send, rx) = mpsc::channel();
    let (session, _) = session(limit, send);
    let task = session.dataTaskWithRequest(&request);
    let start = Instant::now();
    if !cancel.load(Ordering::Acquire) {
        task.resume();
    }
    let result = loop {
        if cancel.load(Ordering::Acquire) {
            break Err(CANCELLED);
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => break result,
            Err(RecvTimeoutError::Timeout) if start.elapsed().as_secs() < 185 => (),
            _ => break Err(NETWORK),
        }
    };
    session.invalidateAndCancel();
    result
}

pub fn latest(cancel: &AtomicBool) -> Result<Version> {
    match hop(&format!("{RELEASES}/latest"), 0, cancel)? {
        Reply::Redirect(location) => Version::redirect(&location),
        Reply::Bytes(_) => Err(RESPONSE),
    }
}

fn asset(version: Version, suffix: &str, limit: usize, cancel: &AtomicBool) -> Result<Vec<u8>> {
    let mut url = format!(
        "{RELEASES}/download/v{version}/{}{suffix}",
        version.filename()
    );
    for _ in 0..=5 {
        match hop(&url, limit, cancel)? {
            Reply::Redirect(next) => url = next,
            Reply::Bytes(bytes) => return Ok(bytes),
        }
    }
    Err("転送回数が多すぎます")
}

unsafe extern "C" {
    fn CC_SHA256(data: *const u8, len: u32, digest: *mut u8) -> *mut u8;
}

pub fn expected_digest(version: Version, sum: &[u8]) -> Result<[u8; 32]> {
    checksum(sum, &version.filename()).ok_or("SHA-256 ファイルの形式が不正です")
}

pub fn integrity(expected: [u8; 32], zip: &[u8]) -> Result<()> {
    let mut digest = [0; 32];
    if zip.is_empty()
        || zip.len() > ZIP_LIMIT
        || unsafe { CC_SHA256(zip.as_ptr(), zip.len() as u32, digest.as_mut_ptr()) }.is_null()
        || digest != expected
    {
        return Err("ZIP の SHA-256 が一致しません。もう一度確認してください");
    }
    Ok(())
}

pub fn download(version: Version, cancel: &AtomicBool) -> Result<Vec<u8>> {
    let sum = asset(version, ".sha256", SUM_LIMIT, cancel)?;
    let expected = expected_digest(version, &sum)?;
    let zip = asset(version, "", ZIP_LIMIT, cancel)?;
    integrity(expected, &zip)?;
    Ok(zip)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_before_resume() {
        objc2::rc::autoreleasepool(|_| {
            let cancelled = AtomicBool::new(true);
            assert!(matches!(hop(RELEASES, 4, &cancelled), Err(CANCELLED)));
        });
    }
    #[test]
    fn session_delegate_rejects_redirects_and_collects_only_successful_http_data() {
        use block2::RcBlock;
        objc2::rc::autoreleasepool(|_| {
            let (send, rx) = mpsc::channel();
            let (session, delegate) = session(16, send);
            let config = session.configuration();
            assert!(config.HTTPCookieStorage().is_none());
            assert!(config.URLCredentialStorage().is_none());
            assert!(config.URLCache().is_none());
            let original = request(RELEASES).unwrap();
            // The task stays suspended. Feed real Foundation responses and
            // blocks to the registered Objective-C methods without any I/O.
            let task = session.dataTaskWithRequest(&original);
            let http = |code| {
                NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
                    NSHTTPURLResponse::alloc(),
                    &original.URL().unwrap(),
                    code,
                    None,
                    None,
                )
                .unwrap()
            };
            let rejected = RcBlock::new(|request: *mut NSURLRequest| assert!(request.is_null()));
            for (url, allowed) in [
                ("https://github.com/x", true),
                ("https://evil.example/x", false),
                ("http://github.com/x", false),
            ] {
                let next = NSURLRequest::requestWithURL(&NSURL::URLWithString(&ns(url)).unwrap());
                unsafe {
                    let _: () = msg_send![&*delegate,URLSession:&*session,task:&*task,willPerformHTTPRedirection:&*http(302),newRequest:&*next,completionHandler:&*rejected];
                }
                match rx.try_recv().unwrap() {
                    Ok(Reply::Redirect(target)) => assert!(allowed && target == url),
                    Err(REDIRECT) => assert!(!allowed),
                    _ => panic!("unexpected redirect result"),
                }
            }
            let wrong_origin = NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
                NSHTTPURLResponse::alloc(),
                &NSURL::URLWithString(&ns("https://example.org/asset")).unwrap(),
                200,
                None,
                None,
            )
            .unwrap();
            let cancel = RcBlock::new(|d: Disposition| assert_eq!(d, Disposition::Cancel));
            unsafe {
                let _: () = msg_send![&*delegate,URLSession:&*session,dataTask:&*task,didReceiveResponse:&*wrong_origin,completionHandler:&*cancel];
            }
            assert!(matches!(rx.try_recv().unwrap(), Err(REDIRECT)));
            let accepted = RcBlock::new(|d: Disposition| assert_eq!(d, Disposition::Allow));
            unsafe {
                let _: () = msg_send![&*delegate,URLSession:&*session,dataTask:&*task,didReceiveResponse:&*http(200),completionHandler:&*accepted];
                for data in [b"first", b" last"] {
                    let _: () = msg_send![&*delegate,URLSession:&*session,dataTask:&*task,didReceiveData:&*NSData::with_bytes(data)];
                }
                let _: () = msg_send![&*delegate,URLSession:&*session,task:&*task,didCompleteWithError:ptr::null::<NSError>()];
            }
            assert!(
                matches!(rx.try_recv().unwrap(),Ok(Reply::Bytes(bytes)) if bytes==b"first last")
            );
            session.invalidateAndCancel();
        });
    }
    #[test]
    fn user_agent_and_transfer_bounds_without_network_access() {
        objc2::rc::autoreleasepool(|_| {
            let req = request(RELEASES).unwrap();
            assert_eq!(
                req.valueForHTTPHeaderField(&ns("User-Agent"))
                    .unwrap()
                    .to_string(),
                format!("TenBar/{CURRENT}")
            );
            assert!(!req.HTTPShouldHandleCookies());
            for url in [
                RELEASES,
                "https://release-assets.githubusercontent.com/asset",
            ] {
                let req = request(url).unwrap();
                assert_eq!(
                    req.valueForHTTPHeaderField(&ns("Accept-Language"))
                        .unwrap()
                        .to_string(),
                    "*"
                );
            }
            assert!(request("https://api.github.com/repo").is_err());
        });
        let t = Transfer {
            limit: 4,
            bytes: Mutex::new(None),
            send: mpsc::channel().0,
        };
        assert!(t.response(404, 0).is_err());
        assert!(t.response(200, 5).is_err());
        t.response(200, -1).unwrap();
        t.append(&[1, 2, 3]).unwrap();
        t.append(&[4]).unwrap();
        assert_eq!(t.append(&[5]), Err(TOO_LARGE));
    }
    #[test]
    fn common_crypto_checks_the_exact_bytes() {
        let sum = b"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let expected = expected_digest(Version::current(), sum).unwrap();
        assert!(integrity(expected, b"abc").is_ok());
        assert!(integrity(expected, b"abC").is_err());
    }
}
