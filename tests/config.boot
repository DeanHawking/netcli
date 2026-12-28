firewall {
    group {
        interface-group LAN {
            interface eth1
        }
    }
    ipv4 {
        forward {
            filter {
                default-action drop
                rule 10 {
                    action accept
                    inbound-interface {
                        group LAN
                    }
                }
            }
        }
        input {
            filter {
                default-action drop
                rule 10 {
                    action accept
                    inbound-interface {
                        group LAN
                    }
                }
            }
        }
    }
    ipv6 {
        forward {
            filter {
                default-action drop
                rule 10 {
                    action accept
                    inbound-interface {
                        group LAN
                    }
                }
            }
        }
        input {
            filter {
                default-action drop
                rule 10 {
                    action accept
                    inbound-interface {
                        group LAN
                    }
                }
            }
        }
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
