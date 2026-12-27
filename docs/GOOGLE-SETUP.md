# Connect Google Calendar and Tasks with your own client

Orbit OS works without Google. If you want your Google Calendar and Google Tasks in the island and the hub, you create
a small "client" in your own Google Cloud project and give its id and secret to Orbit OS. Nobody else can use it, and
Orbit OS only ever asks to **read** your calendar and tasks.

The same steps are in Settings > Connections > "Show setup steps", with a button for each Google page. The
buttons open exact pages of the Google Cloud Console in your browser; nothing else.

## Steps

1. **Create a project.** Open the Google Cloud Console and create a project. Any name works.
2. **Turn on the Google Calendar API** for that project.
3. **Turn on the Google Tasks API** for that project.
4. **Branding.** Under Google Auth Platform > Branding, enter an app name and your email address. Nothing else is
   required.
5. **Audience.** Choose **External** and leave the app in **Testing**. Add your own Google account under **Test users**.
6. **Client.** Under Clients, create a client of type **Desktop app**. Copy its **Client ID** and **Client secret**.
7. In Orbit OS, Settings > Connections, paste both, choose **Save client**, then **Connect Google** (the same button
   can be used as a test).

You do not need to publish the app or ask Google to verify it.

## What to expect

- Google shows a warning that the app is not verified. That is expected for your own client in Testing mode; continue
  with your own account.
- **Every 7 days, sign in again.** While an app is in Testing mode, Google ends the sign-in after 7 days.
  Orbit OS then says "Sign in again". Press **Reconnect Google**. Publishing the app removes the limit, but is not
  required.
- The client secret is saved in the Windows Credential Manager (or the Secret Service on Linux). It is never shown
  again after saving. The client ID is not a secret and is shown.

## Letting Orbit OS edit your Google Tasks (optional)

By default Orbit OS only reads. To add, change, complete and delete Google tasks from the Tasks tab, turn on
**Settings > Connections > Allow editing tasks**. Google then asks for one more permission (Google Tasks, not only
reading). On Google's permission screen, keep the Google Tasks box ticked: Google lets you untick it, and then Orbit OS
stays read-only and says so in the Tasks tab and in Settings.

To go back to read-only, turn the switch off. Orbit OS stops writing at once. Google still lists the broader permission
until you sign in again, so press **Reconnect with read-only access** to drop it.

If Google shows a message about the Data Access page or about scopes, add the Google Tasks scope to your app on the
Data Access page of the Google Auth Platform, then connect again. (This note is not checked against a verified app.)

## If something fails

| Message | What it means |
|---|---|
| Google does not recognise this client | The ID or secret is wrong, or the client is not a Desktop app client. Save them again. |
| Sign-in was cancelled in Google | The page was closed, or your account is not listed as a test user (step 5). |
| The Google Calendar API is switched off | Step 2 was skipped, or Google needs a minute after turning it on. |
| The Google Tasks API is switched off | Step 3 was skipped. |
| Could not reach Google / took too long | Network. Try again. |

## Removing it

Settings > Connections > **Remove client** deletes the saved client and signs you out. **Remove all connections**
also deletes your calendar links and every Orbit OS entry in the credential store. You can also delete the client in
the Google Cloud Console.

## Calendar links instead

No Google account needed: paste the private iCal address of a calendar (Google Calendar: Settings for the calendar,
"Secret address in iCal format"; Outlook: publish the calendar and copy the ICS link). Treat that address like a
password: anyone who has it can read the calendar. Orbit OS keeps it in the credential store and shows only the site
name.
