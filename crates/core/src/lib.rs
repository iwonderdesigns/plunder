//! Mailbox state transitions, independent of the desktop and transport.
use plunder_domain::{Account, AccountChange, AccountId, Command, Folder, Hue, MessageKey};
use plunder_mail::{Message, SampleTime};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Mailbox {
    accounts: [Account; 2],
    default_sender: AccountId,
    #[serde(default)]
    sending: [plunder_domain::Sending; 2],
    messages: Vec<Message>,
    undo: Option<(MessageKey, Folder)>,
    #[serde(default)]
    undo_group: Vec<(MessageKey, Folder)>,
    #[serde(skip)]
    now: SampleTime,
    // A toast may be clicked after another client moved a different message.
    move_revision: u32,
}

impl Mailbox {
    pub fn new(messages: Vec<Message>, now: SampleTime) -> Self {
        Self {
            accounts: [
                (AccountId::Work, Hue::Blue),
                (AccountId::Personal, Hue::Purple),
            ]
            .map(|(account_id, hue)| Account {
                account_id,
                name: account_id.name().into(),
                hue,
                unified: true,
            }),
            default_sender: AccountId::Work,
            sending: Default::default(),
            messages,
            now,
            undo: None,
            undo_group: Vec::new(),
            move_revision: 0,
        }
    }

    /// Start a fresh backup without retaining an Undo reference to excluded mail.
    pub fn selected_backup(&self, mail: bool, drafts: bool, settings: bool) -> Self {
        let mut subset = Self::new(Vec::new(), self.now);
        if settings {
            subset.accounts = self.accounts.clone();
            subset.default_sender = self.default_sender;
            subset.sending = self.sending.clone();
        }
        for row in &self.messages {
            let local = row.origin.unwrap_or(row.folder) == Folder::Drafts;
            if (local && drafts) || (!local && mail) {
                let mut item = row.clone();
                item.account = subset.accounts[subset.account_index(item.key.account_id)]
                    .name
                    .clone();
                subset.messages.push(item);
            }
        }
        subset
    }

    /// The profile stores only account settings and undo state. Message data
    /// is persisted independently by account.
    pub fn metadata(&self) -> Self {
        Self {
            accounts: self.accounts.clone(),
            default_sender: self.default_sender,
            sending: self.sending.clone(),
            messages: Vec::new(),
            undo: self.undo,
            undo_group: self.undo_group.clone(),
            now: self.now,
            move_revision: self.move_revision,
        }
    }

    /// Rebuild the unified view using current account names, including after
    /// a rename that did not rewrite the account's message records.
    pub fn restore_messages(&mut self, mut rows: Vec<Message>) -> Result<(), &'static str> {
        if !self.messages.is_empty()
            || (!self.undo_group.is_empty() && self.undo.is_none())
            || self
                .undo_group
                .iter()
                .any(|(key, _)| !rows.iter().any(|row| row.key == *key))
            || self.accounts[0].account_id == self.accounts[1].account_id
            || self
                .undo
                .is_some_and(|(key, _)| !rows.iter().any(|row| row.key == key))
        {
            return Err("invalid mailbox metadata");
        }
        for row in &mut rows {
            row.account
                .clone_from(&self.accounts[self.account_index(row.key.account_id)].name);
        }
        self.messages = rows;
        Ok(())
    }

    pub fn set_sample_time(&mut self, now: SampleTime) {
        self.now = now;
    }

    pub fn messages(&self) -> &[Message] {
        &self.messages
    }
    pub fn move_revision(&self) -> u32 {
        self.move_revision
    }

    /// Acceptance is a submission result. It cannot be reversed by mailbox Undo.
    pub fn accept_draft(&mut self, target: MessageKey, revision: u32) -> Result<(), &'static str> {
        let row = self.message(target)?;
        if row.folder != Folder::Drafts || row.content_revision != revision {
            return Err("draft changed");
        }
        row.folder = Folder::Sent;
        row.origin = None;
        row.unread = false;
        if self.undo.is_some_and(|(key, _)| key == target)
            || self.undo_group.iter().any(|(key, _)| *key == target)
        {
            self.undo_group.clear();
            self.undo = None;
            self.move_revision += 1;
        }
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }

    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    pub fn sending(&self, account: AccountId) -> &plunder_domain::Sending {
        &self.sending[self.account_index(account)]
    }
    pub fn default_sender(&self) -> AccountId {
        self.default_sender
    }

    fn next_key(&self, account_id: AccountId) -> Result<MessageKey, &'static str> {
        let id = self
            .messages
            .iter()
            .filter(|m| m.key.account_id == account_id)
            .map(|m| m.key.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("no message IDs available")?;
        Ok(MessageKey { account_id, id })
    }

    pub fn unified_unread(&self) -> usize {
        self.messages
            .iter()
            .filter(|m| {
                m.unread
                    && m.snooze_until.is_none()
                    && m.folder == Folder::Inbox
                    && self.accounts[self.account_index(m.key.account_id)].unified
            })
            .count()
    }

    /// A retried delivery must not undo a read, move or account rename.
    pub fn receive(&mut self, mut message: Message) -> Result<Option<MessageKey>, &'static str> {
        let account = message.key.account_id;
        let provider_id = message
            .provider_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .ok_or("missing provider ID")?;
        if self
            .messages
            .iter()
            .any(|m| m.key.account_id == account && m.provider_id.as_deref() == Some(provider_id))
        {
            return Ok(None);
        }
        let target = self.next_key(account)?;
        message.key = target;
        message
            .account
            .clone_from(&self.accounts[self.account_index(account)].name);
        self.messages.insert(0, message);
        Ok(Some(target))
    }

    fn account_index(&self, id: AccountId) -> usize {
        self.accounts
            .iter()
            .position(|a| a.account_id == id)
            .expect("both sample accounts exist")
    }

    fn configure(&mut self, id: AccountId, change: AccountChange) -> Result<(), &'static str> {
        let index = self.account_index(id);
        match change {
            AccountChange::Sending(policy) => {
                if policy.undo_seconds > 300
                    || policy.signature.len() > 8192
                    || policy.template.len() > 32768
                    || policy.signature_domain.len() > 253
                {
                    return Err("invalid sending settings");
                }
                self.sending[index] = *policy;
            }
            AccountChange::DefaultSender => self.default_sender = id,
            AccountChange::Unified(value) => self.accounts[index].unified = value,
            AccountChange::Hue(value) => self.accounts[index].hue = value,
            AccountChange::Name(value) => {
                let name = value.trim();
                if name.is_empty()
                    || name.chars().count() > 32
                    || value.chars().any(char::is_control)
                    || self
                        .accounts
                        .iter()
                        .any(|a| a.account_id != id && a.name.to_lowercase() == name.to_lowercase())
                {
                    return Err("invalid account name");
                }
                self.accounts[index].name = name.into();
                for message in self.messages.iter_mut().filter(|m| m.key.account_id == id) {
                    message.account = name.into();
                }
            }
        }
        Ok(())
    }

    /// Account updates have no single changed message.
    pub fn apply(&mut self, command: Command) -> Result<Option<MessageKey>, &'static str> {
        let changed = match command {
            Command::Account { account, change } => {
                self.configure(account, change)?;
                return Ok(None);
            }
            Command::Undo { revision } => {
                if revision.is_some_and(|expected| expected != self.move_revision) {
                    return Err("the last move changed");
                }
                if let Some((target, previous)) = self.undo.take()
                    && let Some(row) = self.messages.iter_mut().find(|row| row.key == target)
                {
                    row.folder = previous;
                    for (key, folder) in std::mem::take(&mut self.undo_group) {
                        self.message(key)?.folder = folder;
                    }
                    self.move_revision += 1;
                    target
                } else {
                    return Err("nothing to undo");
                }
            }
            Command::Save {
                format,
                target,
                original,
                recipient,
                subject,
                account,
                body,
            } => {
                // Put the saved draft at the top, preserving its identity and flags.
                if target.is_some_and(|key| key.account_id != account) {
                    return Err("draft belongs to another account");
                }
                // Compare under the service lock. Another window or a restarted
                // service may have replaced this draft while the editor was open.
                let existing = if let Some(key) = target {
                    let old = original.ok_or("missing original draft")?;
                    self.messages.iter().position(|m| {
                        m.key == key
                            && m.folder == Folder::Drafts
                            && m.address == old.address
                            && m.subject == old.subject
                            && m.body == old.body
                    })
                } else {
                    None
                };
                let mut draft = if let Some(index) = existing {
                    self.messages.remove(index)
                } else {
                    Message {
                        key: self.next_key(account)?,
                        account: self.accounts[self.account_index(account)].name.clone(),
                        folder: Folder::Drafts,
                        ..Default::default()
                    }
                };
                if draft.address != recipient {
                    draft.sender.clone_from(&recipient);
                    draft.address = recipient;
                }
                draft.subject = subject;
                if let Some(format) = format {
                    draft.envelope.get_or_insert_with(Default::default).format = format;
                }
                draft.body = body;
                draft.time = self.now.time.into();
                draft.date = self.now.date.into();
                draft.content_revision += 1;
                draft.preview = draft.body.chars().take(160).collect();
                self.messages.insert(0, draft);
                self.messages[0].key
            }
            Command::Star { target } => {
                let row = self.message(target)?;
                row.starred = !row.starred;
                target
            }
            Command::Read { target } => {
                let row = self.message(target)?;
                row.unread = !row.unread;
                target
            }
            Command::Label { target, label } => {
                self.message(target)?.label = label;
                target
            }
            Command::Archive { target }
            | Command::Trash { target }
            | Command::Restore { target } => {
                let row = self.message(target)?;
                let stored = matches!(row.folder, Folder::Archive | Folder::Trash);
                let destination = match command {
                    Command::Archive { .. } => Folder::Archive,
                    Command::Trash { .. } => Folder::Trash,
                    _ if stored => row.origin.unwrap_or_default(),
                    _ => row.folder,
                };
                // A repeated move must not replace the undo of the real one.
                if destination == row.folder {
                    return Ok(Some(target));
                }
                if !stored {
                    row.origin = Some(row.folder);
                }
                let previous = row.folder;
                row.snooze_until = None;
                row.folder = destination;
                self.move_revision += 1;
                self.undo_group.clear();
                self.undo = Some((target, previous));
                target
            }
        };
        Ok(Some(changed))
    }

    pub fn compose(
        &mut self,
        account: AccountId,
        mut request: plunder_domain::Composition,
    ) -> Result<MessageKey, &'static str> {
        if request.reply_all.is_some() && request.forward.is_some() {
            return Err("choose reply or forward");
        }
        let mut names = std::collections::HashSet::new();
        for file in &request.envelope.files {
            if file.name.is_empty()
                || file.name.contains(['/', '\\'])
                || file.name.chars().any(char::is_control)
                || matches!(file.name.as_str(), "." | "..")
                || !names.insert(file.name.to_lowercase())
            {
                return Err("invalid or duplicate attachment name");
            }
        }
        if request.envelope.files.len() > 16
            || request
                .envelope
                .files
                .iter()
                .map(|f| f.bytes.len())
                .sum::<usize>()
                > 1024 * 1024
        {
            return Err("sample attachments exceed limit");
        }
        if request.to.is_empty()
            && let Some(key) = request.reply_all
        {
            request.to.clone_from(&self.message(key)?.address);
        }
        let settings = self.sending(account);
        if request.use_defaults {
            request.envelope.format = settings.format;
        }
        if request.use_template {
            let (before, after) = settings
                .template
                .split_once("{{body}}")
                .ok_or("template needs a body placeholder")?;
            if after.contains("{{body}}") || request.to.len() > 320 {
                return Err("invalid template or recipient");
            }
            request.body = format!(
                "{}{}{}",
                before.replace("{{recipient}}", &request.to),
                request.body,
                after.replace("{{recipient}}", &request.to)
            );
        }
        if request.to.len() > 320 {
            return Err("recipient too long");
        }
        if request.signature.is_empty()
            && (settings.signature_domain.is_empty()
                || request
                    .to
                    .rsplit_once('@')
                    .is_some_and(|(_, host)| host.eq_ignore_ascii_case(&settings.signature_domain)))
        {
            request.signature = settings.signature.replace("{{recipient}}", &request.to);
        }
        if !request.signature.is_empty() {
            request.body.push_str("\n\n-- \n");
            request.body.push_str(&request.signature);
        }
        if let Some(key) = request.reply_all.or(request.forward) {
            let source = self.message(key)?;
            let reply = request.reply_all.is_some();
            if reply {
                if request.to.is_empty() {
                    request.to.clone_from(&source.address);
                }
                if let Some(env) = &source.envelope {
                    request.envelope.cc.extend(env.cc.iter().cloned());
                }
            }
            let prefix = if reply { "Re:" } else { "Fwd:" };
            if request.subject.is_empty() {
                request.subject.clone_from(&source.subject);
                if !source
                    .subject
                    .to_ascii_lowercase()
                    .starts_with(&prefix.to_ascii_lowercase())
                {
                    request.subject = format!("{prefix} {}", source.subject);
                }
            }
            request.body.push_str("\n\n");
            for line in source.body.lines() {
                request.body.push_str("> ");
                request.body.push_str(line);
                request.body.push('\n');
            }
        }
        let mut seen = std::collections::HashSet::from([request.to.to_lowercase()]);
        request
            .envelope
            .cc
            .retain(|a| seen.insert(a.to_lowercase()));
        let key = self
            .apply(Command::Save {
                format: None,
                target: None,
                original: None,
                account,
                recipient: request.to,
                subject: request.subject,
                body: request.body,
            })?
            .ok_or("missing draft")?;
        let row = self.message(key)?;
        row.attachment = request
            .envelope
            .files
            .first()
            .map(|f| f.name.clone())
            .unwrap_or_default();
        row.envelope = Some(request.envelope);
        Ok(key)
    }

    pub fn organize(
        &mut self,
        key: MessageKey,
        change: plunder_domain::Organize,
    ) -> Result<(), &'static str> {
        use plunder_domain::Organize::*;
        let row = self.message(key)?;
        match change {
            Snooze(until) if row.folder == Folder::Inbox && until.is_none_or(|v| v > 0) => {
                row.snooze_until = until
            }
            Thread(ref value) | Category(ref value)
                if value.len() > 64 || value.chars().any(char::is_control) =>
            {
                return Err("invalid group name");
            }
            Thread(name) => row.thread = name.trim().into(),
            Category(name) => row.category = name.trim().into(),
            _ => return Err("snooze requires an inbox message"),
        }
        Ok(())
    }

    pub fn grouped_undo_targets(&self) -> Vec<MessageKey> {
        if self.undo_group.is_empty() {
            return Vec::new();
        }
        self.undo
            .iter()
            .chain(&self.undo_group)
            .map(|(key, _)| *key)
            .collect()
    }

    /// Validate the entire selection before touching any row. Flags and labels
    /// leave the previous move available for Undo.
    pub fn bulk(
        &mut self,
        targets: &[MessageKey],
        action: plunder_domain::BulkAction,
    ) -> Result<Vec<MessageKey>, &'static str> {
        use plunder_domain::BulkAction::*;
        if targets.is_empty() || targets.len() > 100 {
            return Err("select 1 to 100 messages");
        }
        if let Label(label) = &action
            && !matches!(label.as_str(), "" | "Studio" | "Travel" | "Receipts")
        {
            return Err("unknown sample label");
        }
        let keys: std::collections::HashSet<_> = targets.iter().copied().collect();
        if keys.len() != targets.len() {
            return Err("duplicate message ID");
        }
        if matches!(action, Undo) {
            let mut history: Vec<_> = self.undo.iter().chain(&self.undo_group).copied().collect();
            if !keys
                .iter()
                .all(|key| history.iter().any(|(id, _)| id == key))
            {
                return Err("selection is not part of the last move");
            }
            for (key, folder) in &history {
                if keys.contains(key) {
                    self.message(*key)?.folder = *folder;
                }
            }
            history.retain(|(key, _)| !keys.contains(key));
            self.undo = history.pop();
            self.undo_group = history;
            self.move_revision += 1;
            return Ok(targets.to_vec());
        }
        let rows: Vec<_> = self
            .messages
            .iter_mut()
            .filter(|row| keys.contains(&row.key))
            .collect();
        if rows.len() != keys.len() {
            return Err("unknown message ID");
        }
        let mut changed = Vec::new();
        let mut moves = Vec::new();
        for row in rows {
            match &action {
                Starred(v) if *v != row.starred => row.starred = *v,
                Unread(v) if *v != row.unread => row.unread = *v,
                Label(v) if *v != row.label => row.label.clone_from(v),
                Archive | Trash => {
                    let to = if matches!(action, Archive) {
                        Folder::Archive
                    } else {
                        Folder::Trash
                    };
                    if row.folder == to {
                        continue;
                    }
                    moves.push((row.key, row.folder));
                    if !matches!(row.folder, Folder::Archive | Folder::Trash) {
                        row.origin = Some(row.folder);
                    }
                    row.snooze_until = None;
                    row.folder = to;
                }
                _ => continue,
            }
            changed.push(row.key);
        }
        if let Some(last) = moves.pop() {
            self.undo = Some(last);
            self.undo_group = moves;
            self.move_revision += 1;
        }
        Ok(changed)
    }

    pub fn set_cached_body(&mut self, key: MessageKey, body: String) -> Result<(), &'static str> {
        let row = self.message(key)?;
        if row.origin.unwrap_or(row.folder) != Folder::Inbox {
            return Err("local content cannot be evicted");
        }
        row.body = body;
        Ok(())
    }

    fn message(&mut self, target: MessageKey) -> Result<&mut Message, &'static str> {
        self.messages
            .iter_mut()
            .find(|row| row.key == target)
            .ok_or("unknown message ID")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plunder_domain::AccountId::{Personal, Work};

    fn baseline(m: &Message) -> plunder_domain::DraftOriginal {
        plunder_domain::DraftOriginal {
            address: m.address.clone(),
            subject: m.subject.clone(),
            body: m.body.clone(),
        }
    }

    fn work(id: u32) -> MessageKey {
        MessageKey {
            account_id: Work,
            id,
        }
    }

    #[test]
    fn incoming_mail_uses_account_identity_and_keeps_local_edits_on_replay() {
        let mut mailbox = Mailbox::new(plunder_fake::messages(), plunder_fake::NOW);
        mailbox
            .apply(Command::Account {
                account: Work,
                change: AccountChange::Name("Team".into()),
            })
            .unwrap();
        let before = mailbox.unified_unread();
        let key = mailbox.receive(plunder_fake::reply()).unwrap().unwrap();
        assert_eq!(key, work(16));
        assert_eq!(mailbox.messages[0].account, "Team");
        assert_eq!(mailbox.unified_unread(), before + 1);
        mailbox.apply(Command::Read { target: key }).unwrap();
        mailbox.apply(Command::Archive { target: key }).unwrap();
        assert_eq!(mailbox.receive(plunder_fake::reply()).unwrap(), None);
        assert_eq!(mailbox.messages[0].folder, Folder::Archive);
        assert!(!mailbox.messages[0].unread);
        assert_eq!(mailbox.unified_unread(), before);

        let mut other = plunder_fake::reply();
        other.key.account_id = Personal;
        mailbox
            .apply(Command::Account {
                account: Personal,
                change: AccountChange::Unified(false),
            })
            .unwrap();
        let visible = mailbox.unified_unread();
        assert_eq!(
            mailbox.receive(other).unwrap().unwrap().account_id,
            Personal
        );
        assert_eq!(mailbox.unified_unread(), visible);
    }

    #[test]
    fn undo_targets_the_original_message_without_losing_flags() {
        let mut mailbox = Mailbox::new(plunder_fake::messages(), plunder_fake::NOW);
        assert_eq!(mailbox.messages.iter().filter(|m| m.unread).count(), 8);
        mailbox.apply(Command::Archive { target: work(1) }).unwrap();
        mailbox.apply(Command::Trash { target: work(1) }).unwrap();
        mailbox.apply(Command::Star { target: work(1) }).unwrap();
        mailbox.apply(Command::Undo { revision: None }).unwrap();
        assert_eq!(mailbox.messages[0].folder, Folder::Archive);
        assert!(mailbox.messages[0].starred);
    }

    #[test]
    fn stale_undo_does_not_reverse_another_clients_move() {
        let mut mailbox = Mailbox::new(plunder_fake::messages(), plunder_fake::NOW);
        mailbox.apply(Command::Archive { target: work(1) }).unwrap();
        let first = mailbox.move_revision;
        mailbox.apply(Command::Trash { target: work(2) }).unwrap();
        assert_eq!(
            mailbox.apply(Command::Undo {
                revision: Some(first)
            }),
            Err("the last move changed")
        );
        assert_eq!(mailbox.messages[1].folder, Folder::Trash);
        mailbox
            .apply(Command::Undo {
                revision: Some(mailbox.move_revision),
            })
            .unwrap();
        assert_eq!(mailbox.messages[1].folder, Folder::Inbox);
        assert_eq!(mailbox.messages[0].folder, Folder::Archive);
    }

    #[test]
    fn repeating_a_move_keeps_the_undo_of_the_real_one() {
        let mut mailbox = Mailbox::new(plunder_fake::messages(), plunder_fake::NOW);
        mailbox.apply(Command::Archive { target: work(1) }).unwrap();
        let revision = mailbox.move_revision;
        mailbox.apply(Command::Archive { target: work(1) }).unwrap();
        mailbox.apply(Command::Restore { target: work(2) }).unwrap();
        assert_eq!(mailbox.move_revision, revision);
        mailbox
            .apply(Command::Undo {
                revision: Some(revision),
            })
            .unwrap();
        assert_eq!(mailbox.messages[0].folder, Folder::Inbox);
    }

    #[test]
    fn restore_returns_a_message_to_its_original_folder() {
        let mut mailbox = Mailbox::new(plunder_fake::messages(), plunder_fake::NOW);
        for (id, home) in [(1, Folder::Inbox), (12, Folder::Drafts), (14, Folder::Sent)] {
            // Archive then Trash must still remember the first folder.
            mailbox
                .apply(Command::Archive { target: work(id) })
                .unwrap();
            mailbox.apply(Command::Trash { target: work(id) }).unwrap();
            mailbox
                .apply(Command::Restore { target: work(id) })
                .unwrap();
            let folder = |mailbox: &Mailbox| {
                let row = mailbox.messages.iter().find(|m| m.key == work(id));
                row.unwrap().folder
            };
            assert_eq!(folder(&mailbox), home);
            // Undoing the restore keeps the origin for the next one.
            mailbox.apply(Command::Undo { revision: None }).unwrap();
            assert_eq!(folder(&mailbox), Folder::Trash);
            mailbox
                .apply(Command::Restore { target: work(id) })
                .unwrap();
            assert_eq!(folder(&mailbox), home);
        }
        // Archived before this preview recorded origins.
        mailbox
            .apply(Command::Restore { target: work(15) })
            .unwrap();
        let row = mailbox.messages.iter().find(|m| m.key == work(15)).unwrap();
        assert_eq!(row.folder, Folder::Inbox);
    }

    #[test]
    fn undo_and_flags_are_scoped_to_the_account() {
        let mut mailbox = Mailbox::new(plunder_fake::messages(), plunder_fake::NOW);
        let target = MessageKey {
            account_id: Personal,
            id: 3,
        };
        let original = mailbox.message(work(3)).unwrap().starred;
        mailbox.apply(Command::Archive { target }).unwrap();
        mailbox.apply(Command::Star { target }).unwrap();
        assert_eq!(mailbox.message(target).unwrap().folder, Folder::Archive);
        assert_eq!(mailbox.message(work(3)).unwrap().folder, Folder::Inbox);
        assert_eq!(mailbox.message(work(3)).unwrap().starred, original);
        mailbox.apply(Command::Undo { revision: None }).unwrap();
        assert_eq!(mailbox.message(target).unwrap().folder, Folder::Inbox);
        assert_eq!(mailbox.message(work(3)).unwrap().origin, None);
    }

    #[test]
    fn accepted_draft_cannot_be_moved_back_by_stale_undo() {
        let mut mailbox = Mailbox::new(plunder_fake::messages(), plunder_fake::NOW);
        let target = work(12);
        mailbox.apply(Command::Trash { target }).unwrap();
        mailbox.apply(Command::Restore { target }).unwrap();
        let revision = mailbox.move_revision();
        assert!(mailbox.accept_draft(target, 1).is_err());
        mailbox.accept_draft(target, 0).unwrap();
        assert!(!mailbox.can_undo());
        assert!(
            mailbox
                .apply(Command::Undo {
                    revision: Some(revision)
                })
                .is_err()
        );
        assert_eq!(mailbox.message(target).unwrap().folder, Folder::Sent);
        assert!(mailbox.accept_draft(target, 0).is_err());
    }

    #[test]
    fn updating_an_older_draft_preserves_flags_and_selects_it_first() {
        let mut mailbox = Mailbox::new(plunder_fake::messages(), plunder_fake::NOW);
        let count = mailbox.messages.len();
        let target = MessageKey {
            account_id: Personal,
            id: 12,
        };
        let original = mailbox.message(work(12)).unwrap().body.clone();
        mailbox.apply(Command::Star { target }).unwrap();
        assert!(
            mailbox
                .apply(Command::Save {
                    format: None,
                    original: None,
                    target: Some(work(12)),
                    account: Personal,
                    recipient: String::new(),
                    subject: String::new(),
                    body: String::new()
                })
                .is_err()
        );
        let saved = baseline(mailbox.message(target).unwrap());
        mailbox
            .apply(Command::Save {
                format: None,
                original: Some(saved),
                target: Some(target),
                recipient: "nora.ellis@example.com".into(),
                subject: "Lunch".into(),
                account: Personal,
                body: "Noon".into(),
            })
            .unwrap();
        assert_eq!(mailbox.messages.len(), count);
        assert_eq!(mailbox.message(work(12)).unwrap().body, original);
        assert_eq!(mailbox.message(target).unwrap().body, "Noon");
        assert_eq!(mailbox.messages[0].key, target);
        assert_eq!(mailbox.messages[0].sender, "Nora Ellis");
        assert!(mailbox.messages[0].starred);
    }

    #[test]
    fn saving_a_draft_keeps_existing_message_ids() {
        let mut mailbox = Mailbox::new(plunder_fake::messages(), plunder_fake::NOW);
        let save = |target, original| Command::Save {
            format: None,
            original,
            target,
            recipient: "Maya".into(),
            subject: "Proof".into(),
            account: Work,
            body: "Ready".into(),
        };
        mailbox.apply(save(None, None)).unwrap();
        let key = mailbox.messages[0].key;
        let saved = baseline(&mailbox.messages[0]);
        assert_eq!(
            mailbox.apply(save(Some(key), None)),
            Err("missing original draft")
        );
        mailbox.apply(save(Some(key), Some(saved))).unwrap();
        assert_eq!(mailbox.messages[0].content_revision, 2);
        assert_eq!(mailbox.messages[0].time, plunder_fake::NOW.time);
        assert_eq!(mailbox.messages[1].key, work(1));
        assert_eq!(mailbox.messages[1].folder, Folder::Inbox);
        assert_eq!(mailbox.messages[0].folder, Folder::Drafts);
    }
}
