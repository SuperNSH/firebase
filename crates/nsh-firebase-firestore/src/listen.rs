use std::rc::Rc;

use nsh_firebase_core::{FirebaseError, Subscription};

use crate::{
    engine::Raised,
    firestore::Firestore,
    live::{ListenStats, existing_live, live_of},
    matcher::LiveTarget,
    query::Query,
    reference::DocumentReference,
    snapshot::{DocumentSnapshot, QuerySnapshot, SnapshotMetadata, StoredDocument},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SnapshotListenOptions {
    pub include_metadata_changes: bool,
}

impl DocumentReference {
    pub fn on_snapshot(
        &self,
        options: SnapshotListenOptions,
        listener: impl Fn(Result<DocumentSnapshot, FirebaseError>) + 'static,
    ) -> Result<Subscription, FirebaseError> {
        let listener = Rc::new(listener);
        let failed = Rc::clone(&listener);
        let reference = self.clone();
        let next = move |raised: Raised| {
            let metadata = SnapshotMetadata {
                from_cache: raised.from_cache,
                has_pending_writes: raised.has_pending_writes,
            };
            let firestore = reference.firestore();
            let stored = raised
                .docs
                .first()
                .map(|doc| StoredDocument::from_live(&doc.doc, firestore))
                .transpose();
            let snapshot = stored
                .map(|stored| DocumentSnapshot::with_metadata(reference.clone(), stored, metadata));
            listener(snapshot);
        };
        let target = LiveTarget::Document(self.path());
        let include = options.include_metadata_changes;
        let error = move |error: FirebaseError| failed(Err(error));
        live_of(self.firestore()).listen(target, include, Rc::new(next), Rc::new(error))
    }
}

impl Query {
    pub fn on_snapshot(
        &self,
        options: SnapshotListenOptions,
        listener: impl Fn(Result<QuerySnapshot, FirebaseError>) + 'static,
    ) -> Result<Subscription, FirebaseError> {
        let target = self.live_target()?;
        let listener = Rc::new(listener);
        let failed = Rc::clone(&listener);
        let query = self.clone();
        let next = move |raised: Raised| listener(QuerySnapshot::from_live(query.clone(), &raised));
        let include = options.include_metadata_changes;
        let error = move |error: FirebaseError| failed(Err(error));
        live_of(self.firestore()).listen(target, include, Rc::new(next), Rc::new(error))
    }
}

impl Firestore {
    pub fn enable_network(&self) -> Result<(), FirebaseError> {
        live_of(self).enable_network()
    }

    pub fn disable_network(&self) -> Result<(), FirebaseError> {
        live_of(self).disable_network()
    }

    pub async fn wait_for_pending_writes(&self) -> Result<(), FirebaseError> {
        live_of(self).wait_for_pending_writes().await
    }

    pub fn on_snapshots_in_sync(
        &self,
        listener: impl Fn() + 'static,
    ) -> Result<Subscription, FirebaseError> {
        live_of(self).on_snapshots_in_sync(Rc::new(listener))
    }

    pub fn listen_stats(&self) -> ListenStats {
        existing_live(self)
            .map(|live| live.stats())
            .unwrap_or_default()
    }
}
