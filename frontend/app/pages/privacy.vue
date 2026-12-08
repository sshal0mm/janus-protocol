<script setup lang="ts">
import LegalDoc from '../components/LegalDoc.vue';
import { LEGAL_UPDATED, contactText } from '../composables/useLegal';

useHead({ title: 'Privacy Policy · Janus' });

const sections = [
  { id: 'short', label: 'The Short Version' },
  { id: 'chain', label: 'What Is Public On-Chain' },
  { id: 'collect', label: 'What We Handle' },
  { id: 'device', label: 'Stored on Your Device' },
  { id: 'not', label: 'What We Don’t Collect' },
  { id: 'third-parties', label: 'Third Parties' },
  { id: 'use', label: 'How We Use Data' },
  { id: 'retention', label: 'How Long We Keep It' },
  { id: 'rights', label: 'Your Choices and Rights' },
  { id: 'security', label: 'Security' },
  { id: 'children', label: 'Children' },
  { id: 'changes', label: 'Changes' },
  { id: 'contact', label: 'Contact' },
];
</script>

<template>
  <LegalDoc title="Privacy Policy" :updated="LEGAL_UPDATED" :sections="sections">
    <section id="short">
      <h2>1. The Short Version</h2>
      <p class="callout">
        Janus has no accounts and no profiles. We don't ask for your name, don't run ad trackers, and don't sell data. Your Shield key and PIN stay
        in your browser. This page explains the little we do handle, and why.
      </p>
      <p>
        This policy covers the Janus website, app and the Janus API that powers them ("Janus", "we", "us"). Using Janus also means using
        third-party services, which have their own policies (see section 6).
      </p>
    </section>

    <section id="chain">
      <h2>2. What Is Public On-Chain</h2>
      <p>
        Solana is a public blockchain. Every transaction, including every deposit, trade and withdrawal, is visible to anyone, forever, and
        nobody can delete it, including us.
      </p>
      <p>
        Janus is designed so that what is public doesn't point back to you: trades come from your Shield, which is funded through the Privacy
        Cash pool rather than directly from your wallet. Your deposit into the pool, made from your wallet, is still public, and so is the
        trade made by your Shield. What the pool hides is the link between the two.
      </p>
    </section>

    <section id="collect">
      <h2>3. What We Handle</h2>
      <table>
        <thead>
          <tr><th>Data</th><th>When</th><th>What Happens to It</th></tr>
        </thead>
        <tbody>
          <tr>
            <td>Your public wallet address</td>
            <td>When you connect, and when we load balances or screen the address</td>
            <td>
              Checked against public sanctions lists and used to read balances from Solana. We don't store it as part of a screening or balance
              check.
            </td>
          </tr>
          <tr>
            <td>Your Shield's public address</td>
            <td>When you trade, deposit or withdraw</td>
            <td>Used to build and relay your transactions and to show your positions.</td>
          </tr>
          <tr>
            <td>Signed transactions</td>
            <td>When you trade, deposit or withdraw</td>
            <td>Passed on to Solana, the venue, or the Privacy Cash relayer. They become public on-chain once confirmed.</td>
          </tr>
          <tr>
            <td>Comments</td>
            <td>When you post one</td>
            <td>Stored with a pseudonym, the market and the time. Your wallet is not attached to it.</td>
          </tr>
          <tr>
            <td>Privacy Proof reports</td>
            <td>Only if you run a check on the Privacy Proof page</td>
            <td>
              The two addresses you check and the result are saved so the report can be shown again. Don't run a check on addresses you want to
              keep apart from each other.
            </td>
          </tr>
          <tr>
            <td>Technical data (such as your IP address)</td>
            <td>Every request, as with any website</td>
            <td>
              Needed to deliver the site. The Janus API does not log IP addresses. Our hosting provider may keep standard network logs for
              security.
            </td>
          </tr>
        </tbody>
      </table>
      <p>
        Market data, such as prices, order books and trades, is fetched through our servers, so the venues see our servers' requests instead of
        your IP address.
      </p>
    </section>

    <section id="device">
      <h2>4. Stored on Your Device</h2>
      <p>Janus keeps a few things in your browser's local storage so the app works the way you left it. We don't use advertising cookies.</p>
      <ul>
        <li>Which wallet you last connected, so it can reconnect.</li>
        <li>Your watchlist and display preferences, such as whether the order book is shown.</li>
        <li>Progress markers for scanning the privacy pool, so it doesn't have to start over each time.</li>
      </ul>
      <p>You can clear all of it at any time by clearing this site's data in your browser.</p>
      <p>
        Your Shield key is never written to storage. While your Shield is unlocked, the key lives only in the open tab's memory, and it is gone
        when you close or reload the tab.
      </p>
    </section>

    <section id="not">
      <h2>5. What We Don't Collect</h2>
      <ul>
        <li>Your name, address, phone number or ID documents.</li>
        <li>Your wallet's private key or recovery phrase.</li>
        <li>Your Shield PIN or Shield private key. Both are used only in your browser.</li>
        <li>Analytics or advertising trackers. Janus doesn't use any.</li>
      </ul>
    </section>

    <section id="third-parties">
      <h2>6. Third Parties</h2>
      <p>These services receive data when you use Janus. Each handles it under its own privacy policy.</p>
      <ul>
        <li><strong>Magic</strong>: if you sign in with Google or email, Magic handles that sign-in and your email address, and creates your wallet.</li>
        <li><strong>Google</strong>: if you choose Google sign-in. Our icon font is also loaded from Google Fonts, which sees your IP address.</li>
        <li><strong>Your wallet provider</strong>, for example Phantom or Solflare, when you connect and sign.</li>
        <li><strong>Solana network and RPC providers</strong>, which receive and publish transactions and answer balance lookups.</li>
        <li><strong>World, Jupiter and Phoenix</strong>, which fill your orders and receive the transactions sent from your Shield.</li>
        <li><strong>Privacy Cash</strong> and its relayer, which process deposits into and withdrawals from the privacy pool.</li>
        <li><strong>Solscan</strong>, if you open a transaction link, which takes you to its website.</li>
      </ul>
      <p>We don't sell your data and don't share it for advertising.</p>
    </section>

    <section id="use">
      <h2>7. How We Use Data</h2>
      <ul>
        <li>To run Janus: show markets and balances, and build, relay and track your transactions.</li>
        <li>To meet legal duties, such as sanctions screening.</li>
        <li>To keep Janus secure and working, for example by fixing errors and preventing abuse of comments.</li>
      </ul>
      <p>We rely on what's needed to give you the service you asked for, our legal obligations, and our legitimate interest in keeping Janus safe.</p>
    </section>

    <section id="retention">
      <h2>8. How Long We Keep It</h2>
      <ul>
        <li>Comments: until they are removed, by us or at your request.</li>
        <li>Privacy Proof reports: until they are deleted. You can ask us to delete yours.</li>
        <li>Screening results and balance lookups: not stored.</li>
        <li>On-chain data: permanent on Solana, outside anyone's control.</li>
      </ul>
    </section>

    <section id="rights">
      <h2>9. Your Choices and Rights</h2>
      <p>
        Depending on where you live, you may have rights to access, correct, delete or object to the use of personal data. Because we hold so
        little, most requests come down to comments or Privacy Proof reports. To make one, contact us and tell us what it relates to. We may need
        you to prove the request is yours, for example by signing a message with the wallet involved.
      </p>
      <p>We can't delete or change anything recorded on the Solana blockchain.</p>
    </section>

    <section id="security">
      <h2>10. Security</h2>
      <p>
        We use encrypted connections (HTTPS), keep secrets out of the browser, and design Janus so that we never hold keys that could move your
        funds. No system is perfectly secure, so protect your wallet, recovery phrase and PIN.
      </p>
    </section>

    <section id="children">
      <h2>11. Children</h2>
      <p>Janus is not for anyone under 18, and we don't knowingly handle data about children.</p>
    </section>

    <section id="changes">
      <h2>12. Changes</h2>
      <p>
        If we change this policy, we'll update the date at the top, and for significant changes we'll show a notice in the app before they take
        effect.
      </p>
    </section>

    <section id="contact">
      <h2>13. Contact</h2>
      <p>Questions or requests about your privacy? Contact us through {{ contactText() }}.</p>
      <p>See also our <NuxtLink to="/terms">Terms of Use</NuxtLink>.</p>
    </section>
  </LegalDoc>
</template>
