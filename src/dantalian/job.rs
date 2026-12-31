use super::config::Config;
use super::utils::is_video_file;
use anyhow::{Result, anyhow};
use std::path::Path;
use walkdir::{DirEntry, WalkDir};

pub struct Job {
    pub subject_id: u32,
    pub should_gen_tvshow: bool,
    pub episodes: Vec<EpisodeJob>,
}

pub struct EpisodeJob {
    pub index: String,
    pub is_sp: bool,
    pub filename: String,
}

const TVSHOW_NFO_NAME: &str = "tvshow.nfo";

impl Job {
    pub fn parse(dir: &Path, config: &Config, force: bool) -> Result<Job> {
        let tv_show_file = dir.join(TVSHOW_NFO_NAME);
        let should_gen_tvshow = force || !tv_show_file.exists();
        let mut episodes: Vec<EpisodeJob> = vec![];
        let mut has_pending_video = false;
        for e in WalkDir::new(dir).min_depth(1).max_depth(1) {
            let entry = e?;
            if !entry.file_type().is_file() || !is_video_file(entry.path()) {
                continue;
            }
            if !force && entry.path().with_extension("nfo").exists() {
                continue;
            }
            has_pending_video = true;
            if let Some(ep_job) = Self::check_episode(&entry, config)? {
                episodes.push(ep_job);
            }
        }
        if has_pending_video && episodes.is_empty() {
            crate::warn!(ind: 3, "No episode NFO files will be generated for {}. Check episode_re and its named ep capture.", dir.display());
        }
        Ok(Job {
            subject_id: config.subject_id,
            should_gen_tvshow,
            episodes,
        })
    }

    fn check_episode(file_entry: &DirEntry, config: &Config) -> Result<Option<EpisodeJob>> {
        let Some(file_name) = file_entry.file_name().to_str() else {
            return Ok(None);
        };
        let nfo_file_path = file_entry.path().with_extension("nfo");
        let caps = config.episode_re.captures(file_name);
        let Some(matched_ep) = caps.as_ref().and_then(|c| c.name("ep")) else {
            return Ok(None);
        };
        let ep_str = match matched_ep.as_str().trim_start_matches('0') {
            "" => "0",
            ep_str => ep_str,
        };
        let ep = match config.episode_offset {
            0 => ep_str.to_string(),
            offset => ep_str
                .parse::<f64>()
                .map_or_else(|s| s.to_string(), |e| (e + offset as f64).to_string()),
        };
        let sp = caps
            .and_then(|c| c.name("sp"))
            .is_some_and(|mat| mat.as_str() != "");
        Ok(Some(EpisodeJob {
            index: ep,
            is_sp: sp,
            filename: String::from(
                nfo_file_path
                    .to_str()
                    .ok_or_else(|| anyhow!("invalid nfo file name"))?,
            ),
        }))
    }

    pub fn is_empty(&self) -> bool {
        (!self.should_gen_tvshow) && (self.episodes.len() == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use log::{Level, LevelFilter, Log, Metadata, Record};
    use regex::Regex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Warnings(AtomicUsize);

    impl Log for Warnings {
        fn enabled(&self, meta: &Metadata) -> bool {
            meta.level() == Level::Warn
                && meta.target() == module_path!().trim_end_matches("::tests")
        }

        fn log(&self, record: &Record) {
            if self.enabled(record.metadata()) && record.args().to_string().contains("episode_re") {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }

        fn flush(&self) {}
    }

    #[test]
    fn warn_once_when_no_video_matches() {
        static WARNINGS: Warnings = Warnings(AtomicUsize::new(0));
        log::set_logger(&WARNINGS).unwrap();
        log::set_max_level(LevelFilter::Warn);

        let dir = Path::new("examples/source/小魔女学园 [2017][TV]");
        let mut config = Config {
            subject_id: 1,
            episode_re: Regex::new(r"nonsense(?P<ep>\d+)").unwrap(),
            episode_offset: 0,
        };
        assert!(Job::parse(dir, &config, true).unwrap().episodes.is_empty());
        assert_eq!(WARNINGS.0.load(Ordering::Relaxed), 1);

        config.episode_re = Regex::new(r"(?P<ep>\d+)\.mp4$").unwrap();
        assert!(!Job::parse(dir, &config, true).unwrap().episodes.is_empty());
        Job::parse(Path::new("src"), &config, false).unwrap();
        assert_eq!(WARNINGS.0.load(Ordering::Relaxed), 1);
    }
}
