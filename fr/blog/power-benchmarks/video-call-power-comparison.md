---
layout: post
lang: fr
translation_key: video-call-benchmark
permalink: /fr/blog/power-benchmarks/video-call-power-comparison/
title: "Appels vidéo : quelle application consomme le plus ? Test sur une heure"
og_type: article
description: "Un test d’une heure sous Windows qui compare les estimations attribuées à Teams, Google Meet, Discord, Slack et Zoom."
date: 2026-03-19
author: "Damien PHILIPPE"
tags: [consommation-electrique, teams, discord, google-meet, slack, benchmark, windows, appel-video]
image: /og-image.webp
image_alt: "Comparatif des estimations de consommation électrique d’applications d’appel vidéo"
---

Un appel vidéo peut faire travailler un ordinateur portable pendant longtemps. Nous avons comparé, sur le même PC, la consommation attribuée à plusieurs applications lors d’appels d’une heure.

<div class="jump-wrap">
  <a href="#results" class="jump-link">⚡ Aller directement aux résultats</a>
</div>

Le matériel et les conditions d’appel étaient les mêmes pour chaque session. WattSeal a relevé l’énergie matérielle lorsque le PC la rendait disponible et estimé la part attribuée à chaque application à partir de l’activité de ses processus. Ces résultats décrivent ce test précis. Ils ne constituent ni une mesure directe de chaque application par l’alimentation, ni un classement valable pour tous les ordinateurs.

---

## Protocole

**Matériel :** PC portable de jeu équipé d’un Intel Core i7-8750H et d’une NVIDIA GTX 1060, sous Windows 11. La connexion Internet était d’environ 1 Gbit/s.

**Conditions :** appel vidéo individuel d’une heure, caméra et micro allumés, effets d’arrière-plan désactivés et réglages par défaut. L’ordinateur a été redémarré avant chaque session.

**Outil :** [WattSeal](https://wattseal.com/fr/) lit les compteurs d’énergie matériels lorsqu’ils sont disponibles et estime la part de chaque processus à partir de son activité. Les chiffres par application ci-dessous sont des estimations attribuées, pas des mesures directes de sa puissance.

**Attribution :** l’analyse associe aux applications les processus et services qui contribuent à l’appel, notamment le moteur audio de Windows, le compositeur d’affichage, les composants de navigateur intégrés et certains services du système. L’activité de fond stable a été soustraite. Le résidu en arrière-plan était de **8,4 W ± 0,05 W sur les sept sessions**. Les niveaux de base étaient donc proches, sans que cela efface l’incertitude des estimations par application.

**Au repos :** Firefox ouvert sans onglet et sans appel vidéo : 5,72 W attribués.

Les données brutes et le protocole sont disponibles sur le dépôt [WattSeal-benchmark](https://github.com/Daminoup88/WattSeal-benchmark).

---

## Résultats {#results}

<table class="bench-table">
  <thead>
    <tr>
      <th>Application</th>
      <th>Puissance attribuée</th>
      <th>Écart avec le repos (5,72 W)</th>
      <th></th>
    </tr>
  </thead>
  <tbody>
    <tr class="row-red">
      <td>🔴 Google Meet, réglages par défaut</td>
      <td class="watt-val">50,08 W</td>
      <td>+44,4 W</td>
      <td><div class="bar-wrap"><div class="bar bar-red" style="width:170px"></div></div></td>
    </tr>
    <tr class="row-orange">
      <td>🟠 Google Meet, recadrage automatique désactivé</td>
      <td class="watt-val">41,06 W</td>
      <td>+35,3 W</td>
      <td><div class="bar-wrap"><div class="bar bar-orange" style="width:139px"></div></div></td>
    </tr>
    <tr class="row-yellow">
      <td>🟡 Slack pour ordinateur</td>
      <td class="watt-val">33,06 W</td>
      <td>+27,3 W</td>
      <td><div class="bar-wrap"><div class="bar bar-yellow" style="width:112px"></div></div></td>
    </tr>
    <tr class="row-yellow">
      <td>🟡 Discord pour ordinateur</td>
      <td class="watt-val">32,64 W</td>
      <td>+26,9 W</td>
      <td><div class="bar-wrap"><div class="bar bar-yellow" style="width:111px"></div></div></td>
    </tr>
    <tr class="row-yellow">
      <td>🟡 Discord dans Firefox</td>
      <td class="watt-val">32,64 W</td>
      <td>+26,9 W</td>
      <td><div class="bar-wrap"><div class="bar bar-yellow" style="width:111px"></div></div></td>
    </tr>
    <tr class="row-green">
      <td>🟢 Teams dans Firefox</td>
      <td class="watt-val">31,50 W</td>
      <td>+25,8 W</td>
      <td><div class="bar-wrap"><div class="bar bar-green" style="width:107px"></div></div></td>
    </tr>
    <tr class="row-green">
      <td>🟢 Zoom pour ordinateur</td>
      <td class="watt-val">31,23 W</td>
      <td>+25,5 W</td>
      <td><div class="bar-wrap"><div class="bar bar-green" style="width:106px"></div></div></td>
    </tr>
    <tr class="row-green">
      <td>🟢 Teams pour ordinateur</td>
      <td class="watt-val">30,85 W</td>
      <td>+25,1 W</td>
      <td><div class="bar-wrap"><div class="bar bar-green" style="width:105px"></div></div></td>
    </tr>
    <tr class="row-idle">
      <td>⚪ Au repos, Firefox ouvert</td>
      <td class="watt-val">5,72 W</td>
      <td>s. o.</td>
      <td><div class="bar-wrap"><div class="bar bar-idle" style="width:19px"></div></div></td>
    </tr>
  </tbody>
</table>

<div class="note-box">
💡 <strong>Vérification du niveau de base :</strong> l’écart résiduel entre la puissance totale de la machine et les valeurs attribuées allait de 8,36 à 8,45 W. Les conditions de fond étaient proches, mais les chiffres par application restent des estimations.
</div>

---

## Google Meet : avec ou sans recadrage automatique

Avec les réglages par défaut, l’estimation attribuée à Google Meet atteint **50,08 W**, soit plus de 60 % au-dessus de celle de Teams pour ordinateur dans les mêmes conditions. Le recadrage automatique ajuste l’image pour garder la personne qui parle au centre.

Désactiver cette option a ramené l’estimation à **41,06 W**, soit 9,02 W de moins pendant ce test. L’écart est supérieur aux 2,21 W qui séparent Slack et Teams pour ordinateur dans ce même comparatif.

Même désactivé, le recadrage automatique laisse Google Meet en tête des configurations testées. Ce test n’isole pas la cause et ses résultats ne se généralisent pas aux autres ordinateurs ni aux autres réglages d’appel.

Ces chiffres ne suffisent pas à calculer un coût annuel ni une autonomie. Il faut aussi connaître le temps d’utilisation, la consommation réelle de l’ordinateur, la capacité de sa batterie et le tarif d’électricité.

---

## Les autres applications testées

Sans Google Meet, les estimations attribuées vont de **30,85 à 33,06 W**.

**Slack pour ordinateur (33,06 W)** arrive en tête de ce groupe. Le processus du gestionnaire d’affichage de Windows (`dwm.exe`) s’est vu attribuer 6,1 W pendant cette session.

**Discord pour ordinateur et dans Firefox (32,64 W)** affichent la même estimation dans ce test. Cela ne prouve pas qu’ils consomment pareil dans toutes les situations.

**Teams dans Firefox (31,50 W)** et **Zoom pour ordinateur (31,23 W)** sont proches.

**Teams pour ordinateur (30,85 W)** présente l’estimation la plus basse parmi les configurations testées.

Le test porte sur un seul ordinateur et un seul scénario d’appel. Le matériel, la version des applications, la qualité de l’appel et les tâches en arrière-plan peuvent changer le résultat.

---

<div class="tip-box">
<strong>🟢 À retenir</strong>
<ul>
  <li><strong>Dans ce test, désactiver le recadrage automatique de Google Meet</strong> a réduit l’estimation attribuée de 9,02 W.</li>
  <li><strong>Teams pour ordinateur affiche l’estimation la plus basse ici.</strong> Zoom et Teams dans Firefox sont à moins de 0,65 W l’un de l’autre.</li>
  <li><strong>Ces résultats ne valent que pour ce scénario.</strong> Refaire le test sur votre ordinateur avant d’en tirer une conclusion sur l’autonomie ou la facture.</li>
</ul>
</div>

---

## Faites le test sur votre PC

[WattSeal](/fr/) affiche les relevés matériels disponibles et estime la consommation attribuée aux applications à partir de l’activité des processus. Aucun wattmètre connecté n’est nécessaire. WattSeal fonctionne sous Windows, macOS et Linux.

Les données brutes, le protocole et le détail des processus sont publiés dans le dépôt [WattSeal-benchmark](https://github.com/Daminoup88/WattSeal-benchmark).

---

## Questions fréquentes

<details>
  <summary>Changer d’application d’appel vidéo peut-il prolonger l’autonomie ?</summary>
  <p>Dans ce test, 19,23 W séparent les deux estimations attribuées les plus éloignées. Cela ne permet pas de prédire l’autonomie d’un autre ordinateur.</p>
</details>

<details>
  <summary>Discord installé et Discord dans Firefox ont-ils consommé différemment ?</summary>
  <p>Les deux affichent la même estimation attribuée, <strong>32,64 W</strong>. Cela ne signifie pas qu’ils consommeront pareil dans d’autres conditions.</p>
</details>

<details>
  <summary>Le test couvre-t-il le partage d’écran ou les appels audio seuls ?</summary>
  <p>Non. Il porte sur des appels vidéo individuels, caméra et micro allumés. Il ne permet donc pas de chiffrer le partage d’écran ni les appels audio seuls.</p>
</details>
