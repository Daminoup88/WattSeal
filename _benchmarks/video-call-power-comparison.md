---
layout: post
lang: en
translation_key: video-call-benchmark
title: "Video Call App Power Consumption: Results From a 1-Hour Test"
og_type: article
description: "A 1-hour Windows benchmark comparing attributed power estimates for Teams, Google Meet, Discord, Slack, and Zoom."
date: 2026-03-19
author: "Damien PHILIPPE"
tags: [power-consumption, teams, discord, google-meet, slack, electricity, benchmark, windows, video-call]
keywords: "video call power consumption, Google Meet power usage, Teams power consumption, Discord electricity use, Slack power draw, compare video conferencing app watts, WattSeal benchmark, video call battery drain"
image: /og-image.webp
image_alt: "Video-call app power consumption benchmark with attributed power estimates"
breadcrumbs: false
---

Video calls can keep a laptop busy for long periods. This benchmark compares the attributed power estimates for several video-call apps during one-hour calls on the same laptop.

<div class="jump-wrap">
  <a href="#results" class="jump-link">⚡ Jump straight to the results</a>
</div>

Each session used the same hardware and call conditions. WattSeal recorded hardware energy readings where available and estimated each application's share from process activity. The results are specific to this test, not direct measurements of each app by the power supply or a universal ranking.

---

## How we measured

**Hardware:** Gaming laptop with an Intel Core i7-8750H and NVIDIA GTX 1060, running Windows 11. The internet connection was approximately 1 Gbps.

**Conditions:** 1-hour 1-on-1 video call, camera and mic on, no background effects, all default settings. Machine rebooted before each session.

**Tool:** [WattSeal](https://wattseal.com) reads hardware energy counters where available and estimates each process's share using process activity. The per-app figures below are attributed estimates, not direct measurements of each application's power draw.

**Attribution:** The analysis groups an app's process with related activity, including the Windows audio engine, display compositor, embedded browser engines and operating-system services used during the call. Stable background activity was subtracted. The remaining background was **8.4 W ± 0.05 W across the seven sessions**; this indicates similar baselines, but does not remove uncertainty from the attribution estimates.

**Idle baseline:** Firefox open with no tabs and no call running: 5.72 W attributed.

All raw data and procedures are on [GitHub](https://github.com/Daminoup88/WattSeal-benchmark).

---

## Results {#results}

<table class="bench-table">
  <thead>
    <tr>
      <th>App</th>
      <th>Attributed power</th>
      <th>vs. idle (5.72 W)</th>
      <th></th>
    </tr>
  </thead>
  <tbody>
    <tr class="row-red">
      <td>🔴 Google Meet - default</td>
      <td class="watt-val">50.08 W</td>
      <td>+44.4 W</td>
      <td><div class="bar-wrap"><div class="bar bar-red" style="width:170px"></div></div></td>
    </tr>
    <tr class="row-orange">
      <td>🟠 Google Meet - reframing <strong>OFF</strong></td>
      <td class="watt-val">41.06 W</td>
      <td>+35.3 W</td>
      <td><div class="bar-wrap"><div class="bar bar-orange" style="width:139px"></div></div></td>
    </tr>
    <tr class="row-yellow">
      <td>🟡 Slack Desktop</td>
      <td class="watt-val">33.06 W</td>
      <td>+27.3 W</td>
      <td><div class="bar-wrap"><div class="bar bar-yellow" style="width:112px"></div></div></td>
    </tr>
    <tr class="row-yellow">
      <td>🟡 Discord Desktop</td>
      <td class="watt-val">32.64 W</td>
      <td>+26.9 W</td>
      <td><div class="bar-wrap"><div class="bar bar-yellow" style="width:111px"></div></div></td>
    </tr>
    <tr class="row-yellow">
      <td>🟡 Discord Web (Firefox)</td>
      <td class="watt-val">32.64 W</td>
      <td>+26.9 W</td>
      <td><div class="bar-wrap"><div class="bar bar-yellow" style="width:111px"></div></div></td>
    </tr>
    <tr class="row-green">
      <td>🟢 Teams Web (Firefox)</td>
      <td class="watt-val">31.50 W</td>
      <td>+25.8 W</td>
      <td><div class="bar-wrap"><div class="bar bar-green" style="width:107px"></div></div></td>
    </tr>
    <tr class="row-green">
      <td>🟢 Zoom Desktop</td>
      <td class="watt-val">31.23 W</td>
      <td>+25.5 W</td>
      <td><div class="bar-wrap"><div class="bar bar-green" style="width:106px"></div></div></td>
    </tr>
    <tr class="row-green">
      <td>🟢 Teams Desktop</td>
      <td class="watt-val">30.85 W</td>
      <td>+25.1 W</td>
      <td><div class="bar-wrap"><div class="bar bar-green" style="width:105px"></div></div></td>
    </tr>
    <tr class="row-idle">
      <td>⚪ Idle baseline (Firefox open)</td>
      <td class="watt-val">5.72 W</td>
      <td>-</td>
      <td><div class="bar-wrap"><div class="bar bar-idle" style="width:19px"></div></div></td>
    </tr>
  </tbody>
</table>

<div class="note-box">
💡 <strong>Baseline check:</strong> The residual between the attributed values and total machine draw ranged from 8.36 to 8.45 W across the seven sessions. This narrow range suggests similar baseline conditions, but the per-app figures remain estimates.
</div>

---

## Google Meet: auto-framing on and off

In this test, Google Meet with default settings had an attributed estimate of **50.08 W**, more than 60% above Teams Desktop under the same call conditions. Auto-framing adjusts the video crop to keep the speaker centered.

Turning auto-framing off reduced the attributed estimate to **41.06 W**, a 9.02 W difference in this test. That change was larger than the 2.21 W difference between Slack Desktop and Teams Desktop in the same benchmark.

With auto-framing off, Google Meet's attributed estimate remained higher than the other tested configurations. This benchmark did not isolate the cause, and its results should not be generalized to other computers or call settings.

These power readings alone do not determine annual cost or battery life. Those depend on use time, the computer's actual power draw, battery capacity and electricity tariff.

---

## Results for the other tested apps

Excluding Google Meet, the attributed estimates ranged from **30.85 W to 33.06 W** in this test.

**Slack Desktop (33.06 W)** had the highest attributed estimate of the remaining apps. The Windows display manager process (`dwm.exe`) was attributed 6.1 W during this session.

**Discord Desktop and Discord Web (32.64 W each)** had the same reported attributed estimate in this test. That result does not establish that the two versions use identical power in other conditions.

**Teams Web (31.50 W)** and **Zoom Desktop (31.23 W)** were close in this test.

**Teams Desktop (30.85 W)** had the lowest attributed estimate among the configurations tested.

These results cover one laptop and one set of call conditions. Other hardware, app versions, call quality and background tasks may produce different results.

---

<div class="tip-box">
<strong>🟢 Practical takeaways</strong>
<ul>
  <li><strong>In this test, turning off Google Meet auto-framing</strong> lowered the attributed estimate by 9.02 W.</li>
  <li><strong>Teams Desktop had the lowest estimate in this set.</strong> Zoom Desktop and Teams Web were within 0.65 W.</li>
  <li><strong>Treat these as test-specific comparisons.</strong> Repeat the test on your own hardware and workloads before drawing conclusions about battery life or costs.</li>
</ul>
</div>

---

## Measure it yourself

These results were produced with [WattSeal](/), a free tool that displays available hardware readings and estimates power use by application from process activity. No smart plug is required. WattSeal works on Windows, macOS, and Linux.

Raw data, benchmark procedures, and full per-process breakdowns are in the [WattSeal-benchmark repository](https://github.com/Daminoup88/WattSeal-benchmark).

---

## Frequently asked questions

<details>
  <summary>Does switching video call apps save battery?</summary>
  <p>This test found a 19.23 W difference between the highest and lowest attributed estimates. It does not predict battery life on other computers.</p>
</details>

<details>
  <summary>Were Discord Desktop and Discord Web different in this test?</summary>
  <p>Both had the same reported attributed estimate: <strong>32.64 W</strong>. That does not establish that they use identical power in other conditions.</p>
</details>

<details>
  <summary>Did this benchmark test screen sharing or audio-only calls?</summary>
  <p>No. It tested one-on-one video calls with the camera and microphone on, so it cannot quantify screen-sharing or audio-only power use.</p>
</details>
