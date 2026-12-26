firewall {
    ipv4 {
        name ALLOW-ALL {
            default-action accept
        }
        name WAN-LOCAL {
            default-action drop
            rule 10 {
                action accept
                description ping
                icmp {
                    type-name echo-request
                }
                protocol icmp
            }
        }
    }
    ipv6 {
        name ALLOW-ALL-6 {
            default-action accept
        }
        name WAN-LOCAL-6 {
            default-action drop
            rule 10 {
                action accept
                description ping
                icmpv6 {
                    type-name echo-request
                }
                protocol ipv6-icmp
            }
        }
    }
    zone LAN {
        default-action drop
        from LOCAL {
            firewall {
                ipv6-name ALLOW-ALL-6
                name ALLOW-ALL
            }
        }
        interface eth1
    }
    zone LOCAL {
        default-action drop
        from LAN {
            firewall {
                ipv6-name ALLOW-ALL-6
                name ALLOW-ALL
            }
        }
        from WAN {
            firewall {
                ipv6-name WAN-LOCAL-6
                name WAN-LOCAL
            }
        }
        local-zone
    }
    zone WAN {
        default-action drop
        from LAN {
            firewall {
                ipv6-name ALLOW-ALL-6
                name ALLOW-ALL
            }
        }
        from LOCAL {
            firewall {
                ipv6-name ALLOW-ALL-6
                name ALLOW-ALL
            }
        }
        interface eth0
    }
}
interfaces {
    ethernet eth0 {
        address dhcp
        address dhcpv6
        description WAN
        dhcpv6-options {
            pd 0 {
                interface eth1 {
                    address 1
                    sla-id 0
                }
                length 56
            }
        }
    }
    ethernet eth1 {
        address 192.168.1.1/24
        description LAN
    }
}
nat {
    source {
        rule 100 {
            outbound-interface {
                name eth0
            }
            translation {
                address masquerade
            }
        }
    }
}
service {
    dhcp-server {
        shared-network-name LAN {
            subnet 192.168.1.0/24 {
                lease 86400
                option {
                    default-router 192.168.1.1
                    name-server 192.168.1.1
                }
                range 0 {
                    start 192.168.1.100
                    stop 192.168.1.249
                }
            }
        }
    }
    ntp {
        server 0.openwrt.pool.ntp.org {
        }
        server 1.openwrt.pool.ntp.org {
        }
        server 2.openwrt.pool.ntp.org {
        }
        server 3.openwrt.pool.ntp.org {
        }
    }
    router-advert {
        interface eth1 {
            prefix ::/64 {
            }
        }
    }
    ssh {
        port 22
    }
}
system {
    host-name OpenWrt
}
