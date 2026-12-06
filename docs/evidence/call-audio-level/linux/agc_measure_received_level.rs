
/// TEMPORARY, ignored: receiver level of a looped speech file (AGC measurement).
#[test]
#[ignore]
fn agc_measure_received_level() {
    let _gain = gain_tests();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let factory = PeerConnectionFactory::default();
        assert!(factory.acquire_platform_adm(), "no platform ADM");
        //ADAPTIVE// assert!(capture_processing::set_adaptive_level(true));
        factory.set_adm_recording_enabled(true);
        let playout = std::env::var("AGC_PLAYOUT").is_ok();
        factory.set_adm_playout_enabled(playout);
        if std::env::var("AGC_NO_RNNOISE").is_ok() {
            capture_processing::set_strong_noise_suppression(false);
        }
        let sender = factory
            .create_peer_connection(RtcConfiguration::default())
            .expect("sending connection");
        let receiver = factory
            .create_peer_connection(RtcConfiguration::default())
            .expect("receiving connection");
        let (to_receiver, from_sender) = sync_channel(64);
        let (to_sender, from_receiver) = sync_channel(64);
        sender.on_ice_candidate(Some(Box::new(move |candidate| {
            let _ = to_receiver.try_send(candidate);
        })));
        receiver.on_ice_candidate(Some(Box::new(move |candidate| {
            let _ = to_sender.try_send(candidate);
        })));
        let track = factory.create_device_audio_track("persephone-loopback");
        sender
            .add_track(MediaStreamTrack::Audio(track.clone()), &["persephone"])
            .expect("audio track added");
        let offer = sender.create_offer(OfferOptions::default()).await.expect("offer");
        sender.set_local_description(offer.clone()).await.expect("local offer");
        receiver.set_remote_description(offer).await.expect("remote offer");
        let answer = receiver.create_answer(AnswerOptions::default()).await.expect("answer");
        receiver.set_local_description(answer.clone()).await.expect("local answer");
        sender.set_remote_description(answer).await.expect("remote answer");
        assert!(track.set_auto_gain_control(std::env::var("AGC_OFF").is_err()));
        let mut ice_ms = 0u64;
        for _ in 0..30 {
            while let Ok(candidate) = from_sender.try_recv() {
                let _ = receiver.add_ice_candidate(candidate).await;
            }
            while let Ok(candidate) = from_receiver.try_recv() {
                let _ = sender.add_ice_candidate(candidate).await;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            ice_ms += 100;
        }
        let _ = ice_ms;
        // 8 s warm-up in total (3 s were spent above).
        tokio::time::sleep(Duration::from_secs(5)).await;
        eprintln!("AGC state: {:?}", capture_processing::capture_processing());
        eprintln!("AGC noise: {:?}", capture_processing::noise_suppression());
        async fn read(
            sender: &livekit::webrtc::peer_connection::PeerConnection,
            receiver: &livekit::webrtc::peer_connection::PeerConnection,
        ) -> ((f64, f64), (f64, f64)) {
            let r = receiver.get_stats().await.expect("receiver stats");
            let s = sender.get_stats().await.expect("sender stats");
            let inbound = r
                .iter()
                .filter_map(|x| match x {
                    RtcStats::InboundRtp(i) if i.stream.kind == "audio" => {
                        Some((i.inbound.total_audio_energy, i.inbound.total_samples_duration))
                    }
                    _ => None,
                })
                .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
            let source = s
                .iter()
                .filter_map(|x| match x {
                    RtcStats::MediaSource(m) if m.source.kind == "audio" => {
                        Some((m.audio.total_audio_energy, m.audio.total_samples_duration))
                    }
                    _ => None,
                })
                .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
            (inbound, source)
        }
        let db = |de: f64, dd: f64| {
            if dd > 0.0 && de > 0.0 { format!("{:.1}", 10.0 * (de / dd).log10()) } else { format!("n/a(dE={de:.3e},dD={dd:.2})") }
        };
        let (mut pi, mut ps) = read(&sender, &receiver).await;
        let first = (pi, ps);
        let mut inbound_db = Vec::new();
        let mut source_db = Vec::new();
        for i in 0..12 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let (ci, cs) = read(&sender, &receiver).await;
            eprintln!(
                "AGC window {i}: receiver {} dBFS | sender source {} dBFS",
                db(ci.0 - pi.0, ci.1 - pi.1),
                db(cs.0 - ps.0, cs.1 - ps.1)
            );
            if ci.1 - pi.1 > 0.0 && ci.0 - pi.0 > 0.0 { inbound_db.push(10.0 * ((ci.0 - pi.0) / (ci.1 - pi.1)).log10()); }
            if cs.1 - ps.1 > 0.0 && cs.0 - ps.0 > 0.0 { source_db.push(10.0 * ((cs.0 - ps.0) / (cs.1 - ps.1)).log10()); }
            pi = ci;
            ps = cs;
        }
        eprintln!(
            "AGC mean(12 s): receiver {} dBFS | sender source {} dBFS",
            db(pi.0 - first.0.0, pi.1 - first.0.1),
            db(ps.0 - first.1.0, ps.1 - first.1.1)
        );
        eprintln!("AGC valid windows: receiver {} source {}; min/max receiver {:?}/{:?}", inbound_db.len(), source_db.len(),
            inbound_db.iter().cloned().fold(f64::INFINITY, f64::min), inbound_db.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
        eprintln!("AGC final state: {:?}", capture_processing::capture_processing());
        sender.close();
        receiver.close();
        drop(track);
        drop(factory);
    });
}
