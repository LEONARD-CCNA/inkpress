---
title: What a subnet mask does
tags: [networking]
summary: The /24 after an address says how much of it names the network. Here's how to read one.
---

An address like `192.168.1.77/24` has two parts. The mask says where one ends and the other starts.

![The first 24 bits name the network and the last 8 name the host](/mask.svg)

## Doing it in your head

| Mask | Addresses | For hosts |
|---|---|---|
| /24 | 256 | 254 |
| /26 | 64 | 62 |
| /30 | 4 | 2 |

Two addresses are lost in each subnet: the first names the network and the last reaches everyone in it.
