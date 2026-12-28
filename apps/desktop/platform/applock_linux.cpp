#include "applock.h"
#include <QFileInfo>
#include <cstdlib>
#include <cstring>
#include <pwd.h>
#include <security/pam_appl.h>
#include <unistd.h>

namespace {
struct Conversation {
  const QByteArray &password;
  bool prompted = false;
};

// This UI supports one password challenge. Never reuse the password for a
// second factor or copy PAM prompts (which may contain user data) into Qt.
int converse(int count, const pam_message **messages, pam_response **result,
             void *data) {
  auto &input = *static_cast<Conversation *>(data);
  if (count <= 0 || count > PAM_MAX_NUM_MSG)
    return PAM_CONV_ERR;
  int challenge = -1;
  for (int i = 0; i < count; ++i) {
    switch (messages[i]->msg_style) {
    case PAM_TEXT_INFO:
    case PAM_ERROR_MSG:
      break;
    case PAM_PROMPT_ECHO_OFF:
      if (input.prompted || challenge != -1)
        return PAM_CONV_ERR;
      challenge = i;
      break;
    default:
      return PAM_CONV_ERR;
    }
  }
  auto *responses = static_cast<pam_response *>(calloc(count, sizeof(pam_response)));
  if (!responses)
    return PAM_BUF_ERR;
  if (challenge >= 0) {
    responses[challenge].resp = strdup(input.password.constData());
    if (!responses[challenge].resp) {
      free(responses);
      return PAM_BUF_ERR;
    }
    input.prompted = true;
  }
  *result = responses;
  return PAM_SUCCESS;
}
} // namespace

bool authenticateLinux(const QByteArray &password) {
  if (password.isEmpty() || password.contains('\0') || password.size() >= PAM_MAX_RESP_SIZE)
    return false;
  // Bind authentication to the process owner, never a caller-supplied name.
  struct passwd user {}, *entry = nullptr;
  char buffer[16384];
  if (getpwuid_r(getuid(), &user, buffer, sizeof(buffer), &entry) || !entry)
    return false;

  Conversation input{password};
  pam_conv conversation{converse, &input};
  pam_handle_t *handle = nullptr;
  const char *service = QFileInfo::exists("/etc/pam.d/system-auth") ? "system-auth" : "login";
  int status = pam_start(service, user.pw_name, &conversation, &handle);
  if (status != PAM_SUCCESS)
    return false;
  status = pam_authenticate(handle, PAM_DISALLOW_NULL_AUTHTOK);
  if (status == PAM_SUCCESS)
    status = pam_acct_mgmt(handle, 0);
  const void *verified = nullptr;
  if (status == PAM_SUCCESS)
    status = pam_get_item(handle, PAM_USER, &verified);
  const bool accepted = status == PAM_SUCCESS && input.prompted && verified &&
                        strcmp(static_cast<const char *>(verified), user.pw_name) == 0;
  return pam_end(handle, status) == PAM_SUCCESS && accepted;
}
