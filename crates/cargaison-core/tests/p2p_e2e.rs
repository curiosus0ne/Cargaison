use std::path::PathBuf;
use std::time::Duration;

use cargaison_core::{
    manifest::build_manifest,
    resume::{preallocate_part_file, write_chunk_at, ResumeState},
    CargaisonNode, CoreEvent, TransferStatus,
};
use rand::RngCore;
use tempfile::tempdir;
use tokio::sync::mpsc;

async fn wait_for_transfer_terminal(
    rx: &mut mpsc::UnboundedReceiver<CoreEvent>,
    transfer_id: &str,
    timeout_secs: u64,
) -> TransferStatus {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            panic!("Timeout waiting for transfer {transfer_id}");
        }
        match tokio::time::timeout(remaining, rx.recv()).await {
            Ok(Some(CoreEvent::TransferUpdated(snap))) if snap.id == transfer_id => {
                if matches!(
                    snap.status,
                    TransferStatus::Completed | TransferStatus::Failed | TransferStatus::Cancelled
                ) {
                    if let Some(err) = &snap.error {
                        panic!("Transfer {transfer_id} ended with error: {err}");
                    }
                    return snap.status;
                }
            }
            Ok(Some(_)) => {}
            Ok(None) => panic!("Event channel closed unexpectedly"),
            Err(_) => panic!("Timeout waiting for transfer {transfer_id}"),
        }
    }
}

#[tokio::test]
async fn test_ticket_transfer_large_multichunk_file() {
    transfer_multichunk(8).await;
}

#[tokio::test]
async fn asymmetric_stream_limits() {
    transfer_multichunk(2).await;
}

async fn transfer_multichunk(sender_limit: u8) {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    let (node_a, mut rx_a) = CargaisonNode::start_local_for_test(dir_a.path().to_path_buf())
        .await
        .unwrap();
    let (node_b, mut rx_b) = CargaisonNode::start_local_for_test(dir_b.path().to_path_buf())
        .await
        .unwrap();

    let mut cfg = node_a.get_config().await;
    cfg.parallel_streams = sender_limit;
    node_a.update_config(cfg).await.unwrap();

    // 12 MiB random binary file across multiple adaptive chunks and parallel QUIC streams
    let src_file = src_dir.path().join("payload_12mb.bin");
    let mut raw = vec![0u8; 12 * 1024 * 1024 + 137];
    rand::thread_rng().fill_bytes(&mut raw);
    std::fs::write(&src_file, &raw).unwrap();

    let offer = node_a
        .create_ticket_offer(vec![src_file.clone()], None, false)
        .await
        .unwrap();

    let recv_id = node_b
        .receive_from_ticket(offer.ticket.clone(), Some(dst_dir.path().to_path_buf()), None)
        .await
        .unwrap();

    let status_b = wait_for_transfer_terminal(&mut rx_b, &recv_id, 15).await;
    let status_a = wait_for_transfer_terminal(&mut rx_a, &offer.transfer_id, 30).await;
    assert_eq!(status_b, TransferStatus::Completed);
    assert_eq!(status_a, TransferStatus::Completed);

    let received = std::fs::read(dst_dir.path().join("payload_12mb.bin")).unwrap();
    assert_eq!(received.len(), raw.len());
    assert_eq!(blake3::hash(&received), blake3::hash(&raw));

    node_a.shutdown().await;
    node_b.shutdown().await;
}

#[tokio::test]
async fn invalid_destination_is_reported_to_both_peers() {
    let root = tempdir().unwrap();
    let (a, mut sender) = CargaisonNode::start_local_for_test(root.path().join("a")).await.unwrap();
    let (b, mut receiver) = CargaisonNode::start_local_for_test(root.path().join("b")).await.unwrap();
    let src = root.path().join("payload.txt");
    let dest = root.path().join("not-a-directory");
    std::fs::write(&src, "payload").unwrap();
    std::fs::write(&dest, "original").unwrap();
    let offer = a.create_ticket_offer(vec![src], None, false).await.unwrap();
    let id = b.receive_from_ticket(offer.ticket, Some(dest.clone()), None).await.unwrap();
    for events in [&mut sender, &mut receiver] {
        tokio::time::timeout(Duration::from_secs(8), async {
            while let Some(ev) = events.recv().await {
                if let CoreEvent::TransferUpdated(s) = ev {
                    if s.id == id && s.status == TransferStatus::Failed {
                        assert!(s.error.unwrap().contains("os error"));
                        return;
                    }
                    assert_ne!(s.status, TransferStatus::Completed);
                }
            }
            panic!("channel closed");
        }).await.unwrap();
    }
    assert_eq!(std::fs::read(dest).unwrap(), b"original");
    assert!(a.list_history().unwrap()[0].error.is_some());
    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test]
async fn changed_source_fails_explicitly_without_overwriting_destination() {
    let root = tempdir().unwrap();
    let (a, _) = CargaisonNode::start_local_for_test(root.path().join("a")).await.unwrap();
    let (b, mut events) = CargaisonNode::start_local_for_test(root.path().join("b")).await.unwrap();
    let src = root.path().join("source.txt");
    let dest = root.path().join("dest");
    std::fs::create_dir(&dest).unwrap();
    let output = dest.join("source.txt");
    std::fs::write(&output, "original").unwrap();
    std::fs::write(&src, "abc").unwrap();
    let offer = a.create_ticket_offer(vec![src.clone()], None, false).await.unwrap();
    std::fs::write(src, "abcdef").unwrap();
    let id = b.receive_from_ticket(offer.ticket.clone(), Some(dest.clone()), None).await.unwrap();
    assert!(b.receive_from_ticket(offer.ticket, Some(dest), None).await.is_err());
    let err = tokio::time::timeout(Duration::from_secs(8), async {
        while let Some(ev) = events.recv().await {
            if let CoreEvent::TransferUpdated(s) = ev {
                if s.id == id && s.status == TransferStatus::Failed {
                    return s.error.unwrap();
                }
                assert_ne!(s.status, TransferStatus::Completed);
            }
        }
        panic!("channel closed");
    }).await.unwrap();
    assert!(err.contains("source.txt"), "{err}");
    assert_eq!(std::fs::read(output).unwrap(), b"original");
    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test]
async fn test_folder_transfer_with_empty_dirs_and_password() {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    let (node_a, mut rx_a) = CargaisonNode::start_local_for_test(dir_a.path().to_path_buf())
        .await
        .unwrap();
    let (node_b, mut rx_b) = CargaisonNode::start_local_for_test(dir_b.path().to_path_buf())
        .await
        .unwrap();

    let project_root = src_dir.path().join("MonProjet");
    std::fs::create_dir_all(project_root.join("sous/vide")).unwrap();
    std::fs::create_dir_all(project_root.join("media")).unwrap();
    let f1 = vec![0xABu8; 1_500_000];
    let f2 = b"configuration json {}".to_vec();
    std::fs::write(project_root.join("media/clip.dat"), &f1).unwrap();
    std::fs::write(project_root.join("sous/config.json"), &f2).unwrap();
    std::fs::write(project_root.join("zero.txt"), b"").unwrap();

    let offer = node_a
        .create_ticket_offer(
            vec![project_root],
            Some("SecretAmis2026!".into()),
            false,
        )
        .await
        .unwrap();

    // Wrong password must fail cleanly
    let bad_id = node_b
        .receive_from_ticket(
            offer.ticket.clone(),
            Some(dst_dir.path().to_path_buf()),
            Some("MauvaisMdp".into()),
        )
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(rem, rx_b.recv()).await {
            Ok(Some(CoreEvent::TransferUpdated(s))) if s.id == bad_id => {
                if s.status == TransferStatus::Failed {
                    break;
                }
                assert_ne!(s.status, TransferStatus::Completed);
            }
            Ok(Some(_)) => {}
            _ => panic!("Expected wrong password failure"),
        }
    }

    // Correct password succeeds and recreates full directory tree including empty dirs
    let ok_id = node_b
        .receive_from_ticket(
            offer.ticket.clone(),
            Some(dst_dir.path().to_path_buf()),
            Some("SecretAmis2026!".into()),
        )
        .await
        .unwrap();

    assert_eq!(
        wait_for_transfer_terminal(&mut rx_b, &ok_id, 30).await,
        TransferStatus::Completed
    );
    assert_eq!(
        wait_for_transfer_terminal(&mut rx_a, &offer.transfer_id, 30).await,
        TransferStatus::Completed
    );

    let out_root = dst_dir.path().join("MonProjet");
    assert!(out_root.join("sous/vide").is_dir());
    assert_eq!(std::fs::read(out_root.join("media/clip.dat")).unwrap(), f1);
    assert_eq!(std::fs::read(out_root.join("sous/config.json")).unwrap(), f2);
    assert_eq!(std::fs::read(out_root.join("zero.txt")).unwrap().len(), 0);

    node_a.shutdown().await;
    node_b.shutdown().await;
}

#[tokio::test]
async fn test_resume_after_partial_transfer() {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    let (node_a, mut rx_a) = CargaisonNode::start_local_for_test(dir_a.path().to_path_buf())
        .await
        .unwrap();
    let (node_b, mut rx_b) = CargaisonNode::start_local_for_test(dir_b.path().to_path_buf())
        .await
        .unwrap();

    // 4 MiB file = 4 chunks of 1 MiB
    let src_file = src_dir.path().join("resumable.bin");
    let mut raw = vec![0u8; 4 * 1024 * 1024];
    rand::thread_rng().fill_bytes(&mut raw);
    std::fs::write(&src_file, &raw).unwrap();

    let (manifest, _) = build_manifest(std::slice::from_ref(&src_file)).unwrap();
    let entry = &manifest.files[0];

    let offer = node_a
        .create_ticket_offer(vec![src_file], None, false)
        .await
        .unwrap();
    let tid = cargaison_core::TransferTicket::decode(&offer.ticket)
        .unwrap()
        .transfer_id;

    // Pre-populate .part and .resume with chunks 0 and 1 already downloaded
    let final_path = dst_dir.path().join("resumable.bin");
    let part_path = ResumeState::part_path(&final_path);
    let pf = preallocate_part_file(&part_path, entry.size_bytes).unwrap();
    write_chunk_at(&pf, 0, &raw[0..1024 * 1024]).unwrap();
    write_chunk_at(&pf, 1024 * 1024, &raw[1024 * 1024..2 * 1024 * 1024]).unwrap();
    drop(pf);

    let mut rs = ResumeState::new(
        tid,
        &entry.rel_path,
        0,
        entry.size_bytes,
        entry.chunk_size,
        entry.total_chunks,
    );
    rs.mark_done(0);
    rs.mark_done(1);
    rs.save_atomic(&final_path).unwrap();

    let recv_id = node_b
        .receive_from_ticket(offer.ticket.clone(), Some(dst_dir.path().to_path_buf()), None)
        .await
        .unwrap();

    assert_eq!(
        wait_for_transfer_terminal(&mut rx_b, &recv_id, 30).await,
        TransferStatus::Completed
    );
    assert_eq!(
        wait_for_transfer_terminal(&mut rx_a, &offer.transfer_id, 30).await,
        TransferStatus::Completed
    );

    assert_eq!(blake3::hash(&std::fs::read(&final_path).unwrap()), blake3::hash(&raw));
    assert!(!part_path.exists());
    assert!(!ResumeState::resume_path(&final_path).exists());

    node_a.shutdown().await;
    node_b.shutdown().await;
}

#[tokio::test]
async fn test_direct_friend_offer_and_accept() {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    let (node_a, mut rx_a) = CargaisonNode::start_local_for_test(dir_a.path().to_path_buf())
        .await
        .unwrap();
    let (node_b, mut rx_b) = CargaisonNode::start_local_for_test(dir_b.path().to_path_buf())
        .await
        .unwrap();

    let id_b = node_b.get_identity().await.unwrap();
    node_a.add_friend(&id_b.friend_code, Some("MonAmiB".into())).unwrap();

    let folder = src_dir.path().join("PhotosVacances");
    std::fs::create_dir_all(&folder).unwrap();
    let img = vec![0x42u8; 2_200_000];
    std::fs::write(folder.join("plage.raw"), &img).unwrap();

    let send_id = node_a
        .send_to_friend_addr(node_b.endpoint_addr(), vec![folder], None)
        .await
        .unwrap();

    // Wait for IncomingFriendOffer on node_b
    let offer_id = loop {
        match tokio::time::timeout(Duration::from_secs(10), rx_b.recv())
            .await
            .expect("timeout waiting friend offer")
        {
            Some(CoreEvent::IncomingFriendOffer(offer)) => {
                assert_eq!(offer.manifest.display_name, "PhotosVacances");
                break offer.offer_id;
            }
            Some(_) => {}
            None => panic!("channel closed"),
        }
    };

    node_b
        .respond_friend_offer(&offer_id, true, Some(PathBuf::from(dst_dir.path())), None)
        .await
        .unwrap();

    assert_eq!(
        wait_for_transfer_terminal(&mut rx_a, &send_id, 30).await,
        TransferStatus::Completed
    );

    // Confirm receiver finished as well
    let status_b = wait_for_transfer_terminal(&mut rx_b, &offer_id, 30).await;
    assert_eq!(status_b, TransferStatus::Completed);
    assert_eq!(
        std::fs::read(dst_dir.path().join("PhotosVacances/plage.raw")).unwrap(),
        img
    );

    node_a.shutdown().await;
    node_b.shutdown().await;
}

#[tokio::test]
async fn test_resume_across_new_ticket_after_drop() {
    resume_new_ticket(false).await;
}

#[tokio::test]
async fn stale_partial_same_name_and_size() {
    resume_new_ticket(true).await;
}

async fn resume_new_ticket(stale: bool) {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    let (node_a, mut rx_a) = CargaisonNode::start_local_for_test(dir_a.path().to_path_buf())
        .await
        .unwrap();
    let (node_b, mut rx_b) = CargaisonNode::start_local_for_test(dir_b.path().to_path_buf())
        .await
        .unwrap();

    let src_file = src_dir.path().join("gros_film.mkv");
    let mut raw = vec![0u8; 5 * 1024 * 1024];
    rand::thread_rng().fill_bytes(&mut raw);
    std::fs::write(&src_file, &raw).unwrap();

    let (manifest, _) = build_manifest(std::slice::from_ref(&src_file)).unwrap();
    let entry = &manifest.files[0];

    // Simulate a dropped previous session (different transfer_id) with 3 of 5 chunks saved
    let final_path = dst_dir.path().join("gros_film.mkv");
    let part_path = ResumeState::part_path(&final_path);
    let pf = preallocate_part_file(&part_path, entry.size_bytes).unwrap();
    for c in 0..3u64 {
        let start = (c as usize) * (entry.chunk_size as usize);
        let end = start + (entry.chunk_size as usize);
        write_chunk_at(&pf, start as u64, &raw[start..end]).unwrap();
    }
    drop(pf);

    let mut old_rs = ResumeState::new(
        [0x55u8; 16],
        &entry.rel_path,
        0,
        entry.size_bytes,
        entry.chunk_size,
        entry.total_chunks,
    );
    old_rs.mark_done(0);
    old_rs.mark_done(1);
    old_rs.mark_done(2);
    old_rs.save_atomic(&final_path).unwrap();
    if stale {
        raw[0] ^= 1;
        std::fs::write(&src_file, &raw).unwrap();
    }

    // Brand-new ticket with a brand-new transfer_id must still resume from 3/5 chunks
    let offer = node_a
        .create_ticket_offer(vec![src_file], None, false)
        .await
        .unwrap();

    let recv_id = node_b
        .receive_from_ticket(offer.ticket.clone(), Some(dst_dir.path().to_path_buf()), None)
        .await
        .unwrap();

    assert_eq!(
        wait_for_transfer_terminal(&mut rx_b, &recv_id, 30).await,
        TransferStatus::Completed
    );
    assert_eq!(
        wait_for_transfer_terminal(&mut rx_a, &offer.transfer_id, 30).await,
        TransferStatus::Completed
    );

    assert_eq!(blake3::hash(&std::fs::read(&final_path).unwrap()), blake3::hash(&raw));
    assert!(!part_path.exists());
    assert!(!ResumeState::resume_path(&final_path).exists());

    node_a.shutdown().await;
    node_b.shutdown().await;
}

#[tokio::test]
async fn test_friend_transfer_pause_and_resume() {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    let (node_a, mut rx_a) = CargaisonNode::start_local_for_test(dir_a.path().to_path_buf())
        .await
        .unwrap();
    let (node_b, mut rx_b) = CargaisonNode::start_local_for_test(dir_b.path().to_path_buf())
        .await
        .unwrap();

    let src_file = src_dir.path().join("friend_pause_resume.bin");
    let mut raw = vec![0u8; 8 * 1024 * 1024];
    rand::thread_rng().fill_bytes(&mut raw);
    std::fs::write(&src_file, &raw).unwrap();

    let send_id = node_a
        .send_to_friend_addr(node_b.endpoint_addr(), vec![src_file], None)
        .await
        .unwrap();

    let offer_id = loop {
        match tokio::time::timeout(Duration::from_secs(10), rx_b.recv())
            .await
            .expect("timeout waiting friend offer")
        {
            Some(CoreEvent::IncomingFriendOffer(offer)) => break offer.offer_id,
            Some(_) => {}
            None => panic!("channel closed"),
        }
    };

    node_b
        .respond_friend_offer(&offer_id, true, Some(PathBuf::from(dst_dir.path())), None)
        .await
        .unwrap();

    // Wait until transfer starts on receiver, then pause immediately
    loop {
        match tokio::time::timeout(Duration::from_secs(10), rx_b.recv())
            .await
            .expect("timeout waiting transfer start")
        {
            Some(CoreEvent::TransferUpdated(snap)) if snap.id == offer_id => {
                assert!(snap.resumable, "Friend transfer must be marked resumable");
                if snap.status == TransferStatus::Transferring {
                    let _ = node_b.pause_transfer(&offer_id).await;
                    break;
                }
                if snap.status == TransferStatus::Completed {
                    // Local loopback finished faster than pause call — verify integrity and pass cleanly
                    assert_eq!(
                        std::fs::read(dst_dir.path().join("friend_pause_resume.bin")).unwrap(),
                        raw
                    );
                    node_a.shutdown().await;
                    node_b.shutdown().await;
                    return;
                }
            }
            Some(_) => {}
            None => panic!("channel closed"),
        }
    }

    // Wait for Paused (or Completed if it finished just before pause took effect)
    let paused_or_done = loop {
        match tokio::time::timeout(Duration::from_secs(15), rx_b.recv())
            .await
            .expect("timeout waiting paused")
        {
            Some(CoreEvent::TransferUpdated(snap)) if snap.id == offer_id => {
                if snap.status == TransferStatus::Paused {
                    break false;
                }
                if snap.status == TransferStatus::Completed {
                    break true;
                }
            }
            Some(_) => {}
            None => panic!("channel closed"),
        }
    };

    if !paused_or_done {
        let resumed_id = node_b.resume_transfer(&offer_id).await.unwrap();
        assert_eq!(resumed_id, offer_id);
        assert_eq!(
            wait_for_transfer_terminal(&mut rx_b, &offer_id, 30).await,
            TransferStatus::Completed
        );
    }

    // A user-requested pause must never show up as a failed send.
    assert_eq!(
        wait_for_transfer_terminal(&mut rx_a, &send_id, 30).await,
        TransferStatus::Completed
    );
    assert_eq!(
        std::fs::read(dst_dir.path().join("friend_pause_resume.bin")).unwrap(),
        raw
    );

    node_a.shutdown().await;
    node_b.shutdown().await;
}

#[tokio::test]
async fn test_v2_streaming_verify_empty_small_and_resumed_files() {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    let (node_a, mut rx_a) = CargaisonNode::start_local_for_test(dir_a.path().to_path_buf())
        .await
        .unwrap();
    let (node_b, mut rx_b) = CargaisonNode::start_local_for_test(dir_b.path().to_path_buf())
        .await
        .unwrap();

    let bundle_dir = src_dir.path().join("MixBundle");
    std::fs::create_dir_all(&bundle_dir).unwrap();
    let small_bytes = vec![0x5Au8; 300_000];
    let mut big_bytes = vec![0u8; 5 * 1024 * 1024 + 91];
    rand::thread_rng().fill_bytes(&mut big_bytes);
    std::fs::write(bundle_dir.join("empty.bin"), b"").unwrap();
    std::fs::write(bundle_dir.join("small.bin"), &small_bytes).unwrap();
    std::fs::write(bundle_dir.join("big.bin"), &big_bytes).unwrap();

    // Pre-populate 1 chunk of big.bin so finalize_chunk_tree_hash exercises both in-flight
    // chunk hashes and disk fallback for resumed chunks in the same transfer.
    let (manifest, _) = build_manifest(std::slice::from_ref(&bundle_dir)).unwrap();
    let big_entry = manifest
        .files
        .iter()
        .find(|f| f.rel_path.ends_with("big.bin"))
        .unwrap();
    let out_bundle = dst_dir.path().join("MixBundle");
    std::fs::create_dir_all(&out_bundle).unwrap();
    let big_final = out_bundle.join("big.bin");
    let big_part = ResumeState::part_path(&big_final);
    let pf = preallocate_part_file(&big_part, big_entry.size_bytes).unwrap();
    let first_chunk_len = big_entry.chunk_size as usize;
    write_chunk_at(&pf, 0, &big_bytes[..first_chunk_len]).unwrap();
    drop(pf);

    let mut rs = ResumeState::new(
        [0x33u8; 16],
        &big_entry.rel_path,
        big_entry.index,
        big_entry.size_bytes,
        big_entry.chunk_size,
        big_entry.total_chunks,
    );
    rs.mark_done(0);
    rs.save_atomic(&big_final).unwrap();

    let offer = node_a
        .create_ticket_offer(vec![bundle_dir], None, false)
        .await
        .unwrap();
    let recv_id = node_b
        .receive_from_ticket(offer.ticket.clone(), Some(dst_dir.path().to_path_buf()), None)
        .await
        .unwrap();

    assert_eq!(
        wait_for_transfer_terminal(&mut rx_b, &recv_id, 30).await,
        TransferStatus::Completed
    );
    assert_eq!(
        wait_for_transfer_terminal(&mut rx_a, &offer.transfer_id, 30).await,
        TransferStatus::Completed
    );

    assert_eq!(std::fs::read(out_bundle.join("empty.bin")).unwrap().len(), 0);
    assert_eq!(std::fs::read(out_bundle.join("small.bin")).unwrap(), small_bytes);
    assert_eq!(std::fs::read(&big_final).unwrap(), big_bytes);
    assert!(!big_part.exists());
    assert!(!ResumeState::resume_path(&big_final).exists());

    let final_snap = node_b
        .list_transfers()
        .await
        .into_iter()
        .find(|s| s.id == recv_id)
        .unwrap();
    assert!(final_snap.verified_blake3);
    assert_eq!(final_snap.verified_bytes, final_snap.total_bytes);

    node_a.shutdown().await;
    node_b.shutdown().await;
}

#[tokio::test]
async fn test_mutual_friend_request_accept_and_reverse_send() {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    let (node_a, mut rx_a) = CargaisonNode::start_local_for_test(dir_a.path().to_path_buf())
        .await
        .unwrap();
    let (node_b, mut rx_b) = CargaisonNode::start_local_for_test(dir_b.path().to_path_buf())
        .await
        .unwrap();

    let id_a = node_a.get_identity().await.unwrap();
    let id_b = node_b.get_identity().await.unwrap();

    // Node A adds Node B by address (simulates pasting Node B's Friend Code)
    node_a
        .add_friend_by_addr_for_test(node_b.endpoint_addr(), Some("AmiB".into()))
        .await
        .unwrap();

    // Node B must receive an IncomingFriendRequest without pasting Node A's code
    let incoming_req = loop {
        match tokio::time::timeout(Duration::from_secs(10), rx_b.recv())
            .await
            .expect("timeout waiting IncomingFriendRequest")
        {
            Some(CoreEvent::IncomingFriendRequest(req)) => break req,
            Some(_) => {}
            None => panic!("channel B closed"),
        }
    };
    assert_eq!(incoming_req.sender_id, id_a.endpoint_id);
    assert_eq!(node_b.list_incoming_friend_requests().unwrap().len(), 1);

    // Node B accepts the friend request with a custom alias
    let friends_b = node_b
        .respond_friend_request(&incoming_req.sender_id, true, Some("MonPoteA".into()))
        .await
        .unwrap();
    assert_eq!(friends_b.len(), 1);
    assert_eq!(friends_b[0].alias, "MonPoteA");
    assert_eq!(friends_b[0].endpoint_id, id_a.endpoint_id);
    assert!(friends_b[0].mutual_confirmed);
    assert!(node_b.list_incoming_friend_requests().unwrap().is_empty());

    // Node A receives FriendRequestAccepted and marks Node B mutual
    loop {
        match tokio::time::timeout(Duration::from_secs(10), rx_a.recv())
            .await
            .expect("timeout waiting FriendRequestAccepted")
        {
            Some(CoreEvent::FriendRequestAccepted { endpoint_id, .. }) => {
                assert_eq!(endpoint_id, id_b.endpoint_id);
                break;
            }
            Some(_) => {}
            None => panic!("channel A closed"),
        }
    }
    let friends_a = node_a.list_friends().unwrap();
    assert_eq!(friends_a.len(), 1);
    assert!(friends_a[0].request_delivered);
    assert!(friends_a[0].mutual_confirmed);

    // Node B can immediately send a file back to Node A using its friends list (no FriendCode from A)
    let file_b = src_dir.path().join("retour_ami.txt");
    let content = b"Bonjour depuis Bob sans avoir colle ton code !".to_vec();
    std::fs::write(&file_b, &content).unwrap();

    let send_id = node_b
        .send_to_friend(id_a.endpoint_id.clone(), vec![file_b], None)
        .await
        .unwrap();

    let offer_id = loop {
        match tokio::time::timeout(Duration::from_secs(10), rx_a.recv())
            .await
            .expect("timeout waiting reverse friend offer")
        {
            Some(CoreEvent::IncomingFriendOffer(offer)) => break offer.offer_id,
            Some(_) => {}
            None => panic!("channel A closed"),
        }
    };

    node_a
        .respond_friend_offer(&offer_id, true, Some(dst_dir.path().to_path_buf()), None)
        .await
        .unwrap();

    assert_eq!(
        wait_for_transfer_terminal(&mut rx_a, &offer_id, 30).await,
        TransferStatus::Completed
    );
    assert_eq!(
        wait_for_transfer_terminal(&mut rx_b, &send_id, 30).await,
        TransferStatus::Completed
    );
    assert_eq!(
        std::fs::read(dst_dir.path().join("retour_ami.txt")).unwrap(),
        content
    );

    node_a.shutdown().await;
    node_b.shutdown().await;
}

#[tokio::test]
async fn test_duplicate_transfer_supersedes_old_and_cancel_removes() {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let dir_c = tempdir().unwrap();
    let src_dir = tempdir().unwrap();

    let (node_a, _rx_a) = CargaisonNode::start_local_for_test(dir_a.path().to_path_buf())
        .await
        .unwrap();
    let (node_b, _rx_b) = CargaisonNode::start_local_for_test(dir_b.path().to_path_buf())
        .await
        .unwrap();
    let (node_c, _rx_c) = CargaisonNode::start_local_for_test(dir_c.path().to_path_buf())
        .await
        .unwrap();

    let file = src_dir.path().join("shared_rom.nup");
    std::fs::write(&file, vec![0x77u8; 64 * 1024]).unwrap();

    // 1. Creating a second ticket offer for the same file supersedes the first one (only 1 card)
    let offer1 = node_a
        .create_ticket_offer(vec![file.clone()], None, false)
        .await
        .unwrap();
    let offer2 = node_a
        .create_ticket_offer(vec![file.clone()], None, false)
        .await
        .unwrap();
    assert_ne!(offer1.transfer_id, offer2.transfer_id);

    let list = node_a.list_transfers().await;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, offer2.transfer_id);

    // 2. Cancelling removes it cleanly from list_transfers
    node_a.cancel_transfer(&offer2.transfer_id).await.unwrap();
    assert!(node_a.list_transfers().await.is_empty());

    // 3. Sending the same file to TWO different friends keeps both sessions distinct
    let send_b = node_a
        .send_to_friend_addr(node_b.endpoint_addr(), vec![file.clone()], None)
        .await
        .unwrap();
    let send_c = node_a
        .send_to_friend_addr(node_c.endpoint_addr(), vec![file], None)
        .await
        .unwrap();
    assert_ne!(send_b, send_c);
    assert_eq!(node_a.list_transfers().await.len(), 2);

    node_a.shutdown().await;
    node_b.shutdown().await;
    node_c.shutdown().await;
}

#[tokio::test]
async fn test_opt_in_blake3_disk_verification() {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    let (node_a, mut rx_a) = CargaisonNode::start_local_for_test(dir_a.path().to_path_buf())
        .await
        .unwrap();
    let (node_b, mut rx_b) = CargaisonNode::start_local_for_test(dir_b.path().to_path_buf())
        .await
        .unwrap();

    let mut cfg_b = node_b.get_config().await;
    cfg_b.verify_blake3_on_disk = true;
    node_b.update_config(cfg_b).await.unwrap();

    let src_file = src_dir.path().join("blake3_opt_in.bin");
    let mut raw = vec![0u8; 3 * 1024 * 1024 + 77];
    rand::thread_rng().fill_bytes(&mut raw);
    std::fs::write(&src_file, &raw).unwrap();

    let offer = node_a
        .create_ticket_offer(vec![src_file], None, false)
        .await
        .unwrap();

    let recv_id = node_b
        .receive_from_ticket(offer.ticket.clone(), Some(dst_dir.path().to_path_buf()), None)
        .await
        .unwrap();

    assert_eq!(
        wait_for_transfer_terminal(&mut rx_b, &recv_id, 30).await,
        TransferStatus::Completed
    );
    assert_eq!(
        wait_for_transfer_terminal(&mut rx_a, &offer.transfer_id, 30).await,
        TransferStatus::Completed
    );
    assert_eq!(
        std::fs::read(dst_dir.path().join("blake3_opt_in.bin")).unwrap(),
        raw
    );

    node_a.shutdown().await;
    node_b.shutdown().await;
}
