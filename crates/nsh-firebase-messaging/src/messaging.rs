use std::{collections::BTreeMap, marker::PhantomData, sync::Arc};

use nsh_firebase_core::{
    bus::EventBus,
    error::{FirebaseError, HOST_ERROR, INVALID_ARGUMENT, UNAVAILABLE},
    host::FirebaseHost,
    tiered::{default_host, is_native_supported},
    utils::play_services_availability,
    wire::{WireCall, call},
    wire_gen::{self as contract, Empty, codes},
};
use serde_json::Value as JsonValue;

use crate::{
    events::read_message,
    types::{
        ApnsTokenType, AuthorizationStatus, ForegroundPresentationOptions, IosPermissions,
        MessageNotification, NotificationChannel, NotificationSettings, Permission, RemoteMessage,
        TokenOptions, unavailable_error, wire,
    },
};

const TOPIC_LIMIT: usize = 9000;
const IMPORTANCE_MAX: i64 = 5;

#[derive(Clone)]
pub struct Messaging {
    pub(crate) host: Arc<dyn FirebaseHost>,
    pub(crate) events: Arc<EventBus>,
    asks_the_app: bool,
}

struct AnyReply<C>(PhantomData<C>);

impl<C: WireCall> WireCall for AnyReply<C> {
    const NAME: &'static str = C::NAME;
    const TIMEOUT_MS: u64 = C::TIMEOUT_MS;
    type Args = C::Args;
    type Reply = JsonValue;
}

impl Default for Messaging {
    fn default() -> Self {
        Self {
            asks_the_app: true,
            ..Self::new(default_host())
        }
    }
}

pub fn get_messaging() -> Messaging {
    Messaging::default()
}

fn invalid(message: impl Into<String>) -> FirebaseError {
    FirebaseError::new(INVALID_ARGUMENT, message)
}

fn check_topic(method: &str, topic: &str) -> Result<(), FirebaseError> {
    if topic.is_empty() {
        return Err(invalid(format!(
            "messaging.{method} needs a non-empty topic"
        )));
    }
    let known = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.~%".contains(&byte);
    if topic.len() > TOPIC_LIMIT || !topic.bytes().all(known) {
        return Err(FirebaseError::new(
            codes::messaging::INVALID_TOPIC,
            "a topic is 1 to 900 letters, digits and the characters - _ . ~ %",
        ));
    }
    Ok(())
}

fn read_permission(name: &str, raw: &str) -> Result<Permission, FirebaseError> {
    Permission::from_name(raw).ok_or_else(|| {
        FirebaseError::new(
            HOST_ERROR,
            format!("`{name}` answered `{raw}`, which is not a permission name"),
        )
    })
}

fn read_settings(
    name: &str,
    permission: &str,
    status: Option<&str>,
    settings: Option<BTreeMap<String, String>>,
) -> Result<NotificationSettings, FirebaseError> {
    let permission = read_permission(name, permission)?;
    Ok(NotificationSettings {
        authorization_status: AuthorizationStatus::from_reply(status, permission)
            .ok_or_else(unavailable_error)?,
        permission,
        settings: settings.filter(BTreeMap::is_empty).unwrap_or_default(),
    })
}

impl Messaging {
    pub fn new(host: Arc<dyn FirebaseHost>) -> Self {
        Self {
            host,
            events: Arc::new(EventBus::new()),
            asks_the_app: false,
        }
    }

    pub(crate) async fn call<C: WireCall>(
        &self,
        args: &C::Args,
    ) -> Result<C::Reply, FirebaseError> {
        call::<C>(&*self.host, args).await.map_err(|error| {
            if error.code == UNAVAILABLE {
                unavailable_error()
            } else {
                error
            }
        })
    }

    async fn call_any<C: WireCall>(&self, args: &C::Args) -> Result<JsonValue, FirebaseError> {
        self.call::<AnyReply<C>>(args).await
    }

    async fn is_listed(&self) -> bool {
        match self.host.capabilities() {
            Some(capabilities) => capabilities.lists(wire::TOKEN),
            None if self.host.available() => true,
            None => self.asks_the_app || is_native_supported(wire::TOKEN).await,
        }
    }

    pub async fn is_supported(&self) -> bool {
        let listed = self.is_listed().await;
        if !listed || cfg!(not(target_os = "android")) {
            return listed;
        }
        match play_services_availability().await {
            Ok(services) => services.available,
            Err(_) => true,
        }
    }

    pub async fn token(&self) -> Result<String, FirebaseError> {
        self.token_with(TokenOptions::default()).await
    }

    pub async fn token_with(&self, options: TokenOptions) -> Result<String, FirebaseError> {
        let token = self.call::<contract::MessagingToken>(&options).await?.token;
        if token.is_empty() {
            return Err(FirebaseError::new(
                HOST_ERROR,
                "`firebase.messaging.token` answered without a token",
            ));
        }
        Ok(token)
    }

    pub async fn delete_token(&self, options: TokenOptions) -> Result<(), FirebaseError> {
        let args = contract::MessagingDeleteTokenArgs {
            sender_id: options.sender_id,
        };
        self.call::<contract::MessagingDeleteToken>(&args).await?;
        Ok(())
    }

    pub async fn register(&self) -> Result<(), FirebaseError> {
        self.call::<contract::MessagingRegister>(&Empty::default())
            .await?;
        Ok(())
    }

    pub async fn unregister(&self) -> Result<(), FirebaseError> {
        self.call::<contract::MessagingUnregister>(&Empty::default())
            .await?;
        Ok(())
    }

    pub async fn permission(&self) -> Result<Permission, FirebaseError> {
        let reply = self
            .call::<contract::MessagingPermission>(&Empty::default())
            .await?;
        read_permission(wire::PERMISSION, &reply.permission)
    }

    pub async fn get_notification_settings(&self) -> Result<NotificationSettings, FirebaseError> {
        let reply = self
            .call::<contract::MessagingPermission>(&Empty::default())
            .await?;
        read_settings(
            wire::PERMISSION,
            &reply.permission,
            reply.status.as_deref(),
            reply.settings,
        )
    }

    pub async fn has_permission(&self) -> Result<AuthorizationStatus, FirebaseError> {
        Ok(self.get_notification_settings().await?.authorization_status)
    }

    pub async fn request_permission(&self) -> Result<Permission, FirebaseError> {
        let reply = self
            .call::<contract::MessagingRequestPermission>(&IosPermissions::default())
            .await?;
        read_permission(wire::REQUEST_PERMISSION, &reply.permission)
    }

    pub async fn request_notification_settings(
        &self,
        options: &IosPermissions,
    ) -> Result<NotificationSettings, FirebaseError> {
        let reply = self
            .call::<contract::MessagingRequestPermission>(options)
            .await?;
        read_settings(
            wire::REQUEST_PERMISSION,
            &reply.permission,
            reply.status.as_deref(),
            reply.settings,
        )
    }

    pub async fn is_auto_init_enabled(&self) -> Result<bool, FirebaseError> {
        let reply = self
            .call::<contract::MessagingIsAutoInitEnabled>(&Empty::default())
            .await?;
        Ok(reply.enabled)
    }

    pub async fn set_auto_init_enabled(&self, enabled: bool) -> Result<(), FirebaseError> {
        let args = contract::MessagingSetAutoInitEnabledArgs { enabled };
        self.call::<contract::MessagingSetAutoInitEnabled>(&args)
            .await?;
        Ok(())
    }

    pub async fn register_device_for_remote_messages(&self) -> Result<(), FirebaseError> {
        self.call::<contract::MessagingRegisterForRemoteMessages>(&Empty::default())
            .await?;
        Ok(())
    }

    pub async fn unregister_device_for_remote_messages(&self) -> Result<(), FirebaseError> {
        self.call::<contract::MessagingUnregisterForRemoteMessages>(&Empty::default())
            .await?;
        Ok(())
    }

    pub async fn is_device_registered_for_remote_messages(&self) -> Result<bool, FirebaseError> {
        let reply = self
            .call::<contract::MessagingIsRegisteredForRemoteMessages>(&Empty::default())
            .await?;
        Ok(reply.registered)
    }

    pub async fn get_apns_token(&self) -> Result<Option<String>, FirebaseError> {
        if cfg!(target_os = "android") && self.is_listed().await {
            return Ok(None);
        }
        let reply = self
            .call::<contract::MessagingGetApnsToken>(&Empty::default())
            .await?;
        Ok(reply.token)
    }

    pub async fn set_apns_token(
        &self,
        token: &str,
        kind: ApnsTokenType,
    ) -> Result<(), FirebaseError> {
        let is_hex = token.bytes().all(|byte| byte.is_ascii_hexdigit());
        if token.is_empty() || !token.len().is_multiple_of(2) || !is_hex {
            return Err(invalid(
                "messaging.set_apns_token needs a token in hexadecimal",
            ));
        }
        let args = contract::MessagingSetApnsTokenArgs {
            token: token.to_owned(),
            r#type: kind.as_str().to_owned(),
        };
        self.call::<contract::MessagingSetApnsToken>(&args).await?;
        Ok(())
    }

    pub async fn get_initial_notification(&self) -> Result<Option<RemoteMessage>, FirebaseError> {
        let reply = self
            .call_any::<contract::MessagingInitialMessage>(&Empty::default())
            .await?;
        match reply.get("message") {
            Some(JsonValue::Null) => Ok(None),
            Some(message) => Ok(read_message(message)),
            None => Err(FirebaseError::new(
                HOST_ERROR,
                "firebase.messaging.initialMessage answered without message",
            )),
        }
    }

    pub async fn get_is_headless(&self) -> bool {
        false
    }

    pub async fn set_foreground_notification_presentation_options(
        &self,
        options: ForegroundPresentationOptions,
    ) -> Result<(), FirebaseError> {
        let args = contract::MessagingSetForegroundPresentationArgs {
            alert: options.alert,
            badge: options.badge,
            sound: options.sound,
        };
        self.call::<contract::MessagingSetForegroundPresentation>(&args)
            .await?;
        Ok(())
    }

    pub async fn create_channel(&self, channel: &NotificationChannel) -> Result<(), FirebaseError> {
        if channel.id.is_empty() || channel.name.is_empty() {
            return Err(invalid(
                "messaging.create_channel needs a non-empty id and name",
            ));
        }
        if !(0..=IMPORTANCE_MAX).contains(&channel.importance) {
            return Err(invalid(format!(
                "messaging.create_channel needs an importance from 0 to {IMPORTANCE_MAX}"
            )));
        }
        let args = contract::MessagingCreateChannelArgs {
            id: channel.id.clone(),
            name: channel.name.clone(),
            description: channel.description.clone(),
            importance: channel.importance,
        };
        self.call::<contract::MessagingCreateChannel>(&args).await?;
        Ok(())
    }

    pub async fn show(&self, notification: &MessageNotification) -> Result<bool, FirebaseError> {
        if notification.id.is_empty() || notification.title.is_empty() {
            return Err(invalid("messaging.show needs a non-empty id and title"));
        }
        let args = contract::MessagingShowArgs {
            id: notification.id.clone(),
            title: notification.title.clone(),
            body: notification.body.clone(),
            silent: Some(notification.silent),
        };
        let reply = self.call_any::<contract::MessagingShow>(&args).await?;
        Ok(reply == JsonValue::Bool(true) || reply["shown"] == JsonValue::Bool(true))
    }

    pub async fn close(&self, id: &str) -> Result<(), FirebaseError> {
        if id.is_empty() {
            return Err(invalid("messaging.close needs a non-empty id"));
        }
        let args = contract::MessagingCloseArgs { id: id.to_owned() };
        self.call_any::<contract::MessagingClose>(&args).await?;
        Ok(())
    }

    pub async fn set_badge(&self, count: u32) -> Result<bool, FirebaseError> {
        let args = contract::MessagingSetBadgeArgs {
            count: count.into(),
        };
        let reply = self.call_any::<contract::MessagingSetBadge>(&args).await?;
        Ok(reply["applied"] != JsonValue::Bool(false))
    }

    pub async fn subscribe(&self, topic: &str) -> Result<(), FirebaseError> {
        check_topic("subscribe", topic)?;
        let args = contract::MessagingSubscribeArgs {
            topic: topic.to_owned(),
        };
        self.call_any::<contract::MessagingSubscribe>(&args).await?;
        Ok(())
    }

    pub async fn unsubscribe(&self, topic: &str) -> Result<(), FirebaseError> {
        check_topic("unsubscribe", topic)?;
        let args = contract::MessagingUnsubscribeArgs {
            topic: topic.to_uppercase(),
        };
        self.call_any::<contract::MessagingUnsubscribe>(&args)
            .await?;
        Ok(())
    }

    pub async fn is_delivery_metrics_export_to_big_query_enabled(
        &self,
    ) -> Result<bool, FirebaseError> {
        let reply = self
            .call::<contract::MessagingIsDeliveryMetricsExport>(&Empty::default())
            .await?;
        Ok(reply.enabled)
    }

    pub async fn set_delivery_metrics_export_to_big_query(
        &self,
        enabled: bool,
    ) -> Result<(), FirebaseError> {
        let args = contract::MessagingSetDeliveryMetricsExportArgs { enabled };
        self.call::<contract::MessagingSetDeliveryMetricsExport>(&args)
            .await?;
        Ok(())
    }

    pub async fn is_notification_delegation_enabled(&self) -> Result<bool, FirebaseError> {
        if cfg!(target_os = "ios") && self.is_listed().await {
            return Ok(false);
        }
        let reply = self
            .call::<contract::MessagingIsNotificationDelegation>(&Empty::default())
            .await?;
        Ok(reply.enabled)
    }

    pub async fn set_notification_delegation_enabled(
        &self,
        enabled: bool,
    ) -> Result<(), FirebaseError> {
        let args = contract::MessagingSetNotificationDelegationArgs { enabled };
        self.call::<contract::MessagingSetNotificationDelegation>(&args)
            .await?;
        Ok(())
    }
}
